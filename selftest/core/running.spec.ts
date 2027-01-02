// How tests share a browser and workers.
import { execFileSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { basename } from 'node:path';
import { everytest, expect, freePort, type Project, test } from '../project';

/** The first test leaves what it can in its page. The second one looks for it, and both say which tab they had. */
const LEAVES = `import { test, expect } from 'everytest';
import { createServer } from 'node:http';

let url = '';
test.beforeAll(async () => {
  const server = createServer((_, response) => response.setHeader('content-type', 'text/html').end('<title>Shop</title>'));
  await new Promise<void>((resolve) => server.listen(0, resolve));
  url = \`http://localhost:\${(server.address() as any).port}/\`;
});
test.afterEach(async ({ browser }) => {
  const { targetInfos } = await (await browser.newBrowserCDPSession()).send('Target.getTargets');
  console.log(\`tab \${targetInfos.find((target) => target.url === url).targetId}\`);
});

test('leaves things behind', async ({ page, context }) => {
  await page.goto(url);
  await page.evaluate(() => {
    localStorage.left = sessionStorage.left = 'yes';
    document.cookie = 'left=yes';
  });
  await context.addCookies([{ name: 'left', value: 'yes', url: 'http://never-visited.test' }]);
  if (process.env.LEAVES_MORE) {
    await page.setViewportSize({ width: 300, height: 300 });
    await context.addInitScript(() => { (window as any).left = 'yes'; });
    await page.route('**/*', (route) => route.abort());
    await context.newPage();
  }
});

test('finds none of them', async ({ page, context }) => {
  expect(page.url()).toBe('about:blank');
  await page.goto(url);
  const found = await page.evaluate(() => [localStorage.left, sessionStorage.left, document.cookie, (window as any).left, innerWidth]);
  expect(found).toEqual([undefined, undefined, '', undefined, 1280]);
  expect(await context.cookies()).toEqual([]);
  expect(context.pages()).toHaveLength(1);
});
`;

const tabs = (stdout: string) => new Set(stdout.match(/tab \w+/g)).size;

for (const [given, count] of [
  ['', 2],
  ['--isolate true', 2],
  ['--isolate false', 1],
] as const) {
  test(`nothing is left between tests: ${given || 'by default'}`, async ({ project }) => {
    project.write({ 'a.spec.ts': LEAVES });
    const { stdout, exitCode } = await project.check('-j1', ...given.split(' ').filter(Boolean));
    expect(stdout).toContain('2 passed');
    expect(tabs(stdout)).toBe(count);
    expect(exitCode).toBe(0);
  });
}

test('nothing is left, whatever a test does with a shared context', async ({ project }) => {
  project.write({ 'a.spec.ts': LEAVES });
  project.env.LEAVES_MORE = '1';
  expect((await project.check('-j1', '--isolate', 'false')).stdout).toContain('2 passed');
});

test('isolate can be set in the config, and the command line wins', async ({ project }) => {
  project.write({ 'a.spec.ts': LEAVES, 'everytest.config.ts': 'export default { use: { isolate: false } };' });
  expect(tabs((await project.check('-j1')).stdout)).toBe(1);
  expect(tabs((await project.check('-j1', '--isolate', 'true')).stdout)).toBe(2);
});

/** Each of these waits until the other has begun, which only works side by side. */
const MEET = `import { test, expect } from 'everytest';
import { existsSync, writeFileSync } from 'node:fs';
for (const [me, other] of [['a', 'b'], ['b', 'a']]) {
  test(me, async ({}, info) => {
    writeFileSync(me, '');
    await expect.poll(() => existsSync(other), { timeout: Number(process.env.PATIENCE) }).toBe(true);
    console.log(\`worker \${info.parallelIndex} of \${info.config.workers}\`);
  });
}
`;

test.describe('two tests that wait for each other', () => {
  test.beforeEach(({ project }) => project.write({ 'meet.spec.ts': MEET }));

  test('run side by side', async ({ project }) => {
    project.env.PATIENCE = '20000';
    const { stdout, exitCode } = await project.check('--fully-parallel', '--workers=2');
    expect(stdout.match(/worker . of ./g)!.sort()).toEqual(['worker 0 of 2', 'worker 1 of 2']);
    expect(exitCode).toBe(0);
  });

  for (const given of [['--fully-parallel', '--workers=1'], ['--workers=2']]) {
    test(`run one after the other: ${given.join(' ')}`, async ({ project }) => {
      project.env.PATIENCE = '300';
      expect((await project.check(...given)).stdout).toContain('1 failed, 1 passed');
    });
  }

  for (const runtime of ['native', 'node']) {
    test(`run one after the other in a project with one worker, in ${runtime}`, async ({ project }) => {
      project.env.EVERYTEST_RUNTIME = runtime;
      project.env.PATIENCE = '300';
      project.write({ 'everytest.config.ts': "export default { workers: 2, fullyParallel: true, projects: [{ name: 'few', workers: 1 }, { name: 'many' }] };" });
      expect((await project.check('--project=few')).stdout).toContain('1 failed, 1 passed');
      project.env.PATIENCE = '20000';
      expect((await project.check('--project=many')).stdout).toContain('2 passed');
    });
  }
});

test('a session runs what changed, and stays until it is stopped', async ({ project }) => {
  project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('one', async ({ page }) => { console.log('first'); });\n" });
  expect((await project.checkAgain()).stdout).toContain('first\n');
  project.edit('a.spec.ts', 'first', 'second');
  expect((await project.checkAgain()).stdout).toContain('second\n');
  expect((await project.stop()).stdout).toContain('  stopped 1 session:\n');
  expect((await project.stop()).stdout).toBe('  no session\n');
});

/** Tests of one file that may run at once, each of which writes down that it ran. */
const parallel = (count: number, body: string) => `import { test, expect } from 'everytest';
import { appendFileSync } from 'node:fs';
test.describe.configure({ mode: 'parallel' });
for (let i = 0; i < ${count}; i++) test(\`number \${i}\`, async ({}, { retry }) => {
  appendFileSync('ran', \`\${i} \`);
  ${body}
});
`;

test('workers that go on by themselves stop after enough failures', async ({ project }) => {
  project.write({ 'a.spec.ts': parallel(8, 'expect(i).not.toBe(2);') });
  expect((await project.check('-j', '1', '--max-failures=1')).said).toContain('1 failed');
  expect(project.read('ran')).toBe('0 1 2 ');
});

test('workers that go on by themselves try a failed test again', async ({ project }) => {
  project.write({ 'a.spec.ts': parallel(8, 'expect(i === 2 && !retry).toBe(false);') });
  expect((await project.check('-j', '2', '--retries=1')).said).toMatch(/1 flaky[^]*7 passed/);
  expect(project.read('ran').split(' ').filter(Boolean).sort()).toEqual(['0', '1', '2', '2', '3', '4', '5', '6', '7']);
});

test('workers that go on by themselves wait for the projects before', async ({ project }) => {
  project.write({
    'everytest.config.ts': `export default { projects: [{ name: 'before', testMatch: 'a.spec.ts' }, { name: 'after', testMatch: 'b.spec.ts', dependencies: ['before'] }] };`,
    'a.spec.ts': parallel(8, 'await new Promise((resolve) => setTimeout(resolve, i === 1 ? 300 : 0));\n  appendFileSync("over", "x");'),
    'b.spec.ts': "import { test, expect } from 'everytest';\nimport { readFileSync } from 'node:fs';\ntest('last', () => expect(readFileSync('over', 'utf8')).toBe('xxxxxxxx'));\n",
  });
  const { said, exitCode } = await project.check('-j', '2');
  expect(exitCode, said).toBe(0);
  expect(said).toContain('9 passed');
});

test('nothing goes on after an interruption', async ({ project }) => {
  const port = await freePort();
  project.write({
    'everytest.config.ts': `export default { webServer: { command: 'node server.mjs', port: ${port}, reuseExistingServer: false,
  gracefulShutdown: { signal: 'SIGTERM', timeout: 3000 } } };`,
    // The session waits for it, and its workers must not use the time.
    'server.mjs': `import { createServer } from 'node:http';
process.on('SIGTERM', () => setTimeout(process.exit, 1500));
createServer((_, response) => response.end()).listen(${port});`,
    'a.spec.ts': parallel(150, 'await new Promise((resolve) => setTimeout(resolve, 20));'),
  });
  const script = `"$0" check -j 1 & while ! test -s ran; do sleep 0.02; done; kill $!; sleep 0.3; cp ran then; sleep 1`;
  await project.run(['sh', '-c', script, everytest]);
  expect(project.read('ran')).toBe(project.read('then'));
  expect(project.read('ran').split(' ').length).toBeLessThan(100);
});

/** Every process of this computer, as the system lists them. */
function processes() {
  const list = process.platform === 'win32'
    ? ['powershell', '-NoProfile', '-Command', "Get-CimInstance Win32_Process | ForEach-Object { '{0} {1} {2}' -f $_.ProcessId, $_.ParentProcessId, $_.CommandLine }"]
    : ['ps', '-A', '-ww', '-o', 'pid=,ppid=,args='];
  const said = execFileSync(list[0], list.slice(1), { encoding: 'utf8', maxBuffer: 1 << 26 });
  return [...said.matchAll(/^ *(\d+) +(\d+) (.*)/gm)].map(([, id, parent, line]) => ({ id: Number(id), parent: Number(parent), line }));
}

for (const [how, end] of [
  ['is stopped', (project) => project.stop()],
  ['is killed', (project, session) => project.run([...(process.platform === 'win32' ? ['taskkill', '/F', '/PID'] : ['kill', '-9']), String(session)])],
] as [string, (project: Project, session: number) => Promise<unknown>][]) {
  test(`the browser of a session outlives the command, and ends when the session ${how}`, async ({ project }) => {
    project.write({
      'temporary/.keep': '',
      'a.spec.ts': "import { test } from 'everytest';\ntest('one', async ({ page }) => { await page.goto('data:text/html,one'); });\n",
    });
    // The browser has its profile in there, which tells it from all others.
    for (const name of ['TMPDIR', 'TEMP', 'TMP']) project.env[name] = project.at('temporary');
    const ours = () => processes().filter(({ line }) => line.includes('everytest-chromium-') && line.includes(basename(project.directory)));
    const browser = () => ours().filter(({ line }) => !line.includes('--type=') && !line.includes('crashpad')).map(({ id }) => id);

    expect((await project.checkAgain()).stdout).toContain('1 passed');
    const [first, ...others] = browser();
    expect(first).toBeGreaterThan(0);
    expect(others).toEqual([]);
    project.edit('a.spec.ts', 'html,one', 'html,two');
    expect((await project.checkAgain()).stdout).toContain('1 passed');
    expect(browser()).toEqual([first]);

    const all = new Map(processes().map(({ id, parent }) => [id, parent]));
    await end(project, all.get(all.get(first)!)!);
    await expect.poll(ours, { timeout: 30_000 }).toEqual([]);
    await expect.poll(() => readdirSync(project.at('temporary')).filter((name) => name.startsWith('everytest-chromium-')), { timeout: 30_000 }).toEqual([]);
  });
}

for (const runtime of ['native', 'node']) {
  test(`downloads leave nothing behind (${runtime})`, async ({ project }) => {
    project.write({
      'temporary/.keep': '',
      'a.spec.ts': `import { expect, test } from '@playwright/test';
import { readFileSync } from 'node:fs';
const get = async (page) => {
  await page.setContent('<a download="a.txt" href="data:text/plain,a">Get</a>');
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByText('Get').click()]);
  return download.path();
};
test('two contexts', async ({ page, browser }) => {
  const kept = await get(page);
  const other = await browser.newContext();
  await get(await other.newPage());
  await other.close();
  expect(readFileSync(kept, 'utf8')).toBe('a');
  await get(page);
});
test('none', async ({ page }) => {
  await page.goto('about:blank');
});
`,
    });
    for (const name of ['TMPDIR', 'TEMP', 'TMP']) project.env[name] = project.at('temporary');
    project.env.EVERYTEST_RUNTIME = runtime;
    const { said, exitCode } = await project.check();
    expect(exitCode, said).toBe(0);
    expect(readdirSync(project.at('temporary')).filter((name) => name.endsWith('-downloads'))).toEqual([]);
  });
}

test('interrupted, and run again at once', async ({ project }) => {
  test.skip(process.platform === 'win32', 'its shells cannot interrupt a program, only end it');
  const port = await freePort();
  project.write({
    'playwright.config.ts': `export default { webServer: { command: 'node server.mjs', port: ${port}, reuseExistingServer: false } };`,
    // It still has its port when the next run comes.
    'server.mjs': `import { createServer } from 'node:http';
process.on('SIGTERM', () => setTimeout(process.exit, 500));
createServer((_, response) => response.end()).listen(${port});`,
    'a.spec.ts': `import { test } from '@playwright/test';
import { existsSync, writeFileSync } from 'node:fs';
test('waits', async ({ page }) => {
  if (existsSync('begun')) return;
  writeFileSync('begun', '');
  await page.waitForTimeout(50_000);
});`,
  });
  // Shells keep Ctrl+C from what runs in the background; for the session both are the same.
  const interrupted = `"$0" check & while ! test -e begun; do sleep 0.02; done; kill $!; exec "$0" check`;
  const { said, exitCode } = await project.run(['sh', '-c', interrupted, everytest]);
  expect(said).toContain('1 passed');
  expect(said).not.toContain('Error');
  expect(exitCode).toBe(0);
});

for (const [name, server] of [
  // As a program does that looks for a free port while it is still busy with its start.
  ['opens its port for a moment first', `createServer().listen(port, function () {
  for (const until = Date.now() + 300; Date.now() < until; );
  this.close(() => pages.listen(port));
});`],
  ['never closes a connection', 'createServer({ allowHalfOpen: true }, (socket) => pages.emit("connection", socket)).listen(port);'],
]) {
  test(`a server that ${name}`, async ({ project }) => {
    const port = await freePort();
    project.write({
      'playwright.config.ts': `export default { webServer: { command: 'node server.mjs', port: ${port} } };`,
      'server.mjs': `import { createServer } from 'node:net';
import http from 'node:http';
const port = ${port};
const pages = http.createServer((_, response) => response.end('<h1>Tea</h1>'));
pages.httpAllowHalfOpen = true;
${server}`,
      'a.spec.ts': `import { test, expect } from '@playwright/test';
test('opens', async ({ page }) => {
  await page.goto('http://localhost:${port}/');
  await expect(page.locator('h1')).toHaveText('Tea');
});`,
    });
    const { said, exitCode } = await project.run([everytest, 'check', '--no-session']);
    expect(said).toContain('1 passed');
    expect(exitCode).toBe(0);
  });
}

test.describe('what a server prints', () => {
  /** What the run says of it: on stdout, then on stderr. */
  const heard = async (project: Project, options: string, ...given: string[]) => {
    const port = await freePort();
    project.write({
      'playwright.config.ts': `export default { webServer: { command: 'node server.mjs', port: ${port}, ${options} } };`,
      'server.mjs': `import { createServer } from 'node:http';
console.log('to stdout');
console.error('to stderr');
createServer((_, response) => response.end()).listen(${port});`,
      'a.spec.ts': `import { test } from '@playwright/test'; test('passes', () => {});`,
    });
    const { stdout, stderr, exitCode } = await project.run([everytest, 'check', ...given]);
    expect(exitCode).toBe(0);
    return [stdout, stderr].map((text) => text.split('\n').filter((line) => /to std(out|err)/.test(line)));
  };
  const OUT = '[WebServer] to stdout';
  const ERR = '[WebServer] to stderr';

  // As Playwright does.
  for (const [options, out, err] of [
    ['', [], [ERR]],
    [`stdout: 'pipe'`, [OUT], [ERR]],
    [`stdout: 'ignore', stderr: 'pipe'`, [], [ERR]],
    [`stderr: 'ignore'`, [], []],
    [`stdout: 'pipe', name: 'Shop'`, ['[Shop] to stdout'], ['[Shop] to stderr']],
  ] as const) {
    test(options || 'by default', async ({ project }) => {
      expect(await heard(project, options, '--no-session')).toEqual([out, err]);
      expect(await heard(project, options)).toEqual([out, err]);
      project.env.EVERYTEST_RUNTIME = 'node';
      expect(await heard(project, options, '--no-session')).toEqual([out, err]);
    });
  }

  for (const runtime of ['native', 'node']) {
    test(`with colors, unless somebody wants none: ${runtime}`, async ({ project }) => {
      const port = await freePort();
      project.write({
        'playwright.config.ts': `export default { webServer: { command: 'node server.mjs', port: ${port} } };`,
        'server.mjs': `import { createServer } from 'node:http';
const { FORCE_COLOR, DEBUG_COLORS } = process.env;
console.error('colors', FORCE_COLOR, DEBUG_COLORS);
createServer((_, response) => response.end()).listen(${port});`,
        'a.spec.ts': `import { test } from '@playwright/test'; test('passes', () => {});`,
      });
      project.env.EVERYTEST_RUNTIME = runtime;
      expect((await project.check()).stderr).toContain('[WebServer] colors undefined undefined');
      project.env.NO_COLOR = null;
      expect((await project.check()).stderr).toContain('[WebServer] colors 1 1');
    });
  }

  for (const given of ['--quiet', '--reporter=json']) {
    test(`none of it: ${given}`, async ({ project }) => {
      expect(await heard(project, `stdout: 'pipe'`, given)).toEqual([[], []]);
    });
  }
});

test('everytest stop ends the sessions of this folder, and --all those of every folder', async ({ project }) => {
  const passes = `import { test } from '@playwright/test'; test('passes', () => {});`;
  project.write({ 'one/a.spec.ts': passes, 'one/inside/a.spec.ts': passes, 'two/a.spec.ts': passes });
  const within = (folder: string, command: string) => project.run(['sh', '-c', `cd ${folder} && exec "$0" ${command}`, everytest]);
  for (const folder of ['one', 'one/inside', 'two']) expect((await within(folder, 'check')).exitCode).toBe(0);

  expect((await within('.', 'stop')).stdout).toBe('  no session in this folder; 3 in others, which --all stops\n');
  expect((await within('one', 'stop')).stdout).toBe(`  stopped 1 session:\n    ${project.at('one')}\n`);
  expect((await within('one', 'stop')).stdout).toBe('  no session in this folder; 2 in others, which --all stops\n');
  const all = [project.at('one/inside'), project.at('two')].map((folder) => `    ${folder}\n`);
  expect((await within('one', 'stop --all')).stdout).toBe(`  stopped 2 sessions:\n${all.join('')}`);
  expect((await within('one', 'stop --all')).stdout).toBe('  no session\n');
});

test.describe('with a long path to the folder for temporary files', () => {
  test.beforeEach(({ project }) => {
    project.env.TMPDIR = project.at('long/'.repeat(30));
    project.write({
      [`${'long/'.repeat(30)}file`]: '',
      'node_modules/twice/index.js': 'module.exports = (number) => 2 * number;',
      'a.spec.ts': `import { expect, test } from '@playwright/test';
import twice from 'twice';
test('counts', () => expect(twice(2)).toBe(4));`,
    });
  });

  for (const runtime of ['native', 'node']) {
    test(runtime === 'node' ? 'tests run in Node' : 'Node helps tests in Rust', async ({ project }) => {
      project.env.EVERYTEST_RUNTIME = runtime;
      expect((await project.check()).said).toContain('1 passed');
    });
  }
});

const LIMIT = 'Test timeout of 500ms exceeded.';
/** How each test ends whose time is up, and what it says first. Each as Playwright has it. */
const LIMITS = [
  ['a call', `await page.locator('#nowhere').click();`, 'timedOut', LIMIT],
  ['a call that is caught', `await page.locator('#nowhere').click().catch(() => {});`, 'timedOut', LIMIT],
  ['a call with a limit of its own', `await page.locator('#nowhere').click({ timeout: 50 });`, 'failed', '#nowhere'],
  ['a check', `await expect(page.locator('#nowhere')).toBeVisible();`, 'timedOut', LIMIT],
  ['a check of values', `await expect.poll(() => 1).toBe(2);`, 'failed', 'expect(received)'],
  ['nothing', `await new Promise(() => {});`, 'timedOut', LIMIT],
  ['nothing, after a soft check', `expect.soft(1).toBe(2); await new Promise(() => {});`, 'failed', 'expect(received)'],
  ['meant to fail', `test.fail(); await new Promise(() => {});`, 'timedOut', LIMIT],
  ['late, without having waited', `const end = Date.now() + 510; while (Date.now() < end);`, 'passed', undefined],
  ['late, then it throws', `const end = Date.now() + 510; while (Date.now() < end); throw new Error('mine');`, 'failed', 'mine'],
] as const;
for (const runtime of ['native', 'node']) {
  test(`a test whose time is up: ${runtime}`, async ({ project }) => {
    const tests = LIMITS.map(([title, body]) => `test('${title}', async ({ page }) => { test.setTimeout(500); ${body} });`);
    project.write({ 'a.spec.ts': `import { test, expect } from '@playwright/test';\n${tests.join('\n')}` });
    project.env.EVERYTEST_RUNTIME = runtime;
    const { stdout } = await project.check('--reporter=json');
    const results = JSON.parse(stdout).suites[0].specs.map((spec) => [spec.title, spec.tests[0].status, spec.tests[0].results[0]]);
    expect(results.map(([title, , { status }]) => [title, status])).toEqual(LIMITS.map(([title, , status]) => [title, status]));
    results.forEach(([, , { errors }], at) => expect(errors[0]?.message.includes(LIMITS[at][3])).toBe(LIMITS[at][3] && true));
    expect(results.filter(([, verdict]) => verdict === 'expected').map(([title]) => title)).toEqual(['late, without having waited']);
  });
}

test('a test whose time is up, and a timer that is ahead of the clock', async ({ project }) => {
  project.write({
    'a.spec.ts': `import { test } from '@playwright/test';
const { setTimeout } = globalThis;
globalThis.setTimeout = ((run: () => void, ms: number) => setTimeout(run, ms - 20)) as any;
test('waits', async () => { test.setTimeout(300); await new Promise(() => {}); });`,
  });
  project.env.EVERYTEST_RUNTIME = 'node';
  const { said } = await project.check();
  expect(said).toContain('Test timeout of 300ms exceeded.');
  expect(said).not.toContain('thrown: undefined');
});

test('many files are read ahead by several workers, and each stays itself', async ({ project }) => {
  const names = Array.from({ length: 40 }, (_, i) => `${i + 10}.spec.ts`);
  const text = (name: string) => `import { test } from 'everytest';\ntest('is ${name}', () => {});`;
  project.write(Object.fromEntries(names.map((name) => [name, text(name)])));
  const passed = (said: string) => [...said.matchAll(/✓ (\S+):2 › is (\S+)/g)].map(([, file, title]) => `${file} ${title}`).sort();
  const all = names.map((name) => `${name} ${name}`);
  expect(passed((await project.check('-j', '4', '--reporter', 'list')).stdout)).toEqual(all);

  // One that is broken is named, as when files are read one by one.
  project.write({ '30.spec.ts': 'test(' });
  const [several, one] = [await project.check('-j', '4'), await project.check('-j', '1')];
  expect(several.said).toContain('30.spec.ts');
  expect(several.said.match(/30\.spec\.ts.*/g)).toEqual(one.said.match(/30\.spec\.ts.*/g));
  expect([several.exitCode, one.exitCode]).toEqual([1, 1]);

  // A session runs what a file says now.
  project.write({ '30.spec.ts': text('30.spec.ts') });
  expect(passed((await project.checkAgain('-j', '4', '--reporter', 'list')).stdout)).toEqual(all);
  project.edit('30.spec.ts', 'is 30.spec.ts', 'is changed');
  const changed = passed((await project.checkAgain('-j', '4', '--reporter', 'list')).stdout);
  expect(changed).toEqual(all.map((line) => (line === '30.spec.ts 30.spec.ts' ? '30.spec.ts changed' : line)));
});

test('a session has a console, so that Windows makes none for each program it starts', async ({ project }) => {
  test.skip(process.platform !== 'win32', 'only Windows makes consoles');
  project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('one', () => { console.log(`session ${process.pid}.`); });\n" });
  const [, session] = /session (\d+)\./.exec((await project.checkAgain()).stdout)!;
  // Only who has a console can share it.
  const share = `$kernel = Add-Type -PassThru -Name Kernel -MemberDefinition '
    [DllImport("kernel32")] public static extern bool FreeConsole();
    [DllImport("kernel32")] public static extern bool AttachConsole(uint id);'
    $kernel::FreeConsole() | Out-Null; $shared = $kernel::AttachConsole(${session}); [Console]::Out.Write("shared: $shared")`;
  expect(execFileSync('powershell', ['-NoProfile', '-Command', share], { encoding: 'utf8' })).toBe('shared: True');
});

test('a session sees where a name of the tsconfig leads now', async ({ project }) => {
  const paths = (to: string) => JSON.stringify({ compilerOptions: { paths: { '@/who': [`./${to}.ts`] } } });
  project.write({
    'one.ts': "export const who = 'one';",
    'two.ts': "export const who = 'two';",
    'tsconfig.json': paths('one'),
    'a.spec.ts': "import { test } from 'everytest';\nimport { who } from '@/who';\ntest(`is ${who}`, () => {});",
  });
  expect((await project.checkAgain('--reporter', 'list')).stdout).toContain('› is one');
  project.write({ 'tsconfig.json': paths('two') });
  expect((await project.checkAgain('--reporter', 'list')).stdout).toContain('› is two');
});

for (const runtime of [null, 'node']) {
  test(`a session has the variables of each run, and those of the config${runtime ? ' in Node' : ''}`, async ({ project }) => {
    project.env.EVERYTEST_RUNTIME = runtime;
    project.write({
      'everytest.config.ts': `process.env.FROM_CONFIG = \`config \${process.env.NAME}\`;
export default { globalSetup: './setup.ts', webServer: { command: 'node server.mjs', port: Number(process.env.PORT), timeout: 5000, env: { ADDED: 'yes' } } };`,
      'setup.ts': 'export default () => { process.env.FROM_SETUP = `setup ${process.env.NAME}`; };',
      'server.mjs': `import { createServer } from 'node:http';
const { NAME, FROM_CONFIG, ADDED, PORT } = process.env;
createServer((_, response) => response.end(\`server \${NAME}, \${FROM_CONFIG}, \${ADDED}\`)).listen(PORT);`,
      // Node has no terminal.
      'a.spec.ts': `import { test } from 'everytest';
test('says', async ({ request${runtime ? '' : ', terminal'} }) => {
  const served = await (await request.get(\`http://localhost:\${process.env.PORT}/\`)).text();
  const seen = ${runtime ? "''" : `(await terminal.exec(['sh', '-c', 'echo "terminal \${NAME-undefined}; "'])).stdout.trimEnd() + ' '`};
  console.log(\`test \${process.env.NAME}; \${process.env.FROM_SETUP}; \${seen}\${served}\`);
});`,
    });
    for (const NAME of ['first', 'second', null]) {
      const { said } = await project.run([everytest, 'check'], { NAME, PORT: String(await freePort()) });
      const name = NAME ?? 'undefined';
      const terminal = runtime ? '' : `terminal ${name}; `;
      expect(said).toContain(`test ${name}; setup ${name}; ${terminal}server ${name}, config ${name}, yes\n`);
    }
  });
}

for (const runtime of ['native', 'node']) {
  test(`a worker fixture that cannot end fails the run: ${runtime}`, async ({ project }) => {
    project.env.EVERYTEST_RUNTIME = runtime;
    for (const [end, message] of [[`throw new Error('mine')`, 'mine'], ['await new Promise(() => {})', 'Fixture "it" timeout of 500ms exceeded during teardown.'], ['', '']]) {
      project.write({
        'everytest.config.ts': 'export default { timeout: 500 };',
        'a.spec.ts': `import { test } from '@playwright/test';
          const own = test.extend({ it: [async ({}, use) => { await use(1); ${end} }, { scope: 'worker' }] });
          own('a', ({ it }) => {});`,
      });
      const { said, exitCode } = await project.check();
      expect(said).toContain('1 passed');
      if (message) expect(said).toContain(`! ${message}`);
      expect(exitCode).toBe(message ? 1 : 0);
    }
  });

  test(`a forced click waits for a menu that is not in its place yet: ${runtime}`, async ({ project }) => {
    project.write({
      'a.spec.ts': `import { expect, test } from 'everytest';
test('opens', async ({ page }) => {
  await page.setContent('<div id="menu" style="position: fixed; top: 0; transform: translate(0, -200%)" onclick="this.dataset.pressed = 1">Hide</div>');
  await page.evaluate(() => { setTimeout(() => { document.querySelector<HTMLElement>('#menu')!.style.transform = ''; }, 300); });
  await page.locator('#menu').click({ force: true });
  await expect(page.locator('#menu')).toHaveAttribute('data-pressed', '1');
});
`,
    });
    project.env.EVERYTEST_RUNTIME = runtime;
    const { said, exitCode } = await project.check();
    expect(exitCode, said).toBe(0);
  });
}
