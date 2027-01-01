// The config can put any program in the place of a name, also of a plugin that comes with EveryTest.
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { delimiter, dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { everytest, expect, Project, test } from '../project';

const NOTES = './tools/notes.mjs';
const config = (name: string, more = '') => `export default { plugins: { ${name}: '${NOTES}' }, ${more} };\n`;
const writes = (name: string) => `import { expect, test } from 'everytest';
test('writes', async ({ ${name} }) => {
  await ${name}.write('a.txt', 'hello');
  expect(await ${name}.read('a.txt')).toBe('hello');
  await expect(${name}).toHaveFile('a.txt');
});
`;

/** Writes the example of `plugin new`, and a project that has it as `name`. */
async function set(project: Project, name = 'notes', more = '') {
  await project.run([everytest, 'plugin', 'new', 'fixture', 'tools/notes.mjs']);
  project.write({ 'a.spec.ts': writes(name), 'everytest.config.ts': config(name, more) });
}

/** As when somebody agreed to it and committed the lock file. */
function lock(project: Project) {
  const sha256 = createHash('sha256').update(readFileSync(project.at('tools/notes.mjs'))).digest('hex');
  project.write({ 'everytest.lock': JSON.stringify({ programs: { [NOTES]: { sha256 } } }) });
  project.env.CI = '1';
}

test('a new fixture passes its checks, and tests use it', async ({ project }) => {
  await set(project);
  const checked = await project.run([everytest, 'plugin', 'check', NOTES]);
  expect(checked.stdout).not.toContain('✗');
  expect(checked.stdout.match(/✓/g)).toHaveLength(9);
  expect(checked.exitCode).toBe(0);

  lock(project);
  const { said, exitCode } = await project.check();
  expect(said).toContain('1 passed');
  expect(said).not.toContain('stands in');
  expect(exitCode).toBe(0);
  expect(project.read('files/a.txt')).toBe('hello');
});

for (const name of ['terminal', 'database', 'android']) {
  test(`it takes the place of our ${name}, and the run says so`, async ({ project }) => {
    await set(project, name);
    lock(project);
    const { said, exitCode } = await project.check();
    expect(said.match(/stands in for the plugin/g)).toHaveLength(1);
    expect(said).toContain(`${NOTES} stands in for the plugin ${name}, as the config says`);
    expect(said).toContain('1 passed');
    expect(exitCode).toBe(0);
  });
}

test('another program is the browser, and tests of pages do not notice', async ({ project }) => {
  // It leaves the work to ours, which gets each message through it.
  project.write({
    'tools/notes.mjs': `import { spawn } from 'node:child_process';
import { writeFileSync } from 'node:fs';
writeFileSync('used.txt', '');
const ours = spawn(${JSON.stringify(join(dirname(everytest), 'everytest-chromium'))}, { stdio: ['pipe', 'inherit', 'inherit'] });
process.stdin.pipe(ours.stdin);
`,
    'a.spec.ts': `import { expect, test } from 'everytest';
test('page', async ({ page }) => {
  await page.setContent('<button onclick="this.textContent = 1">0</button>');
  await page.getByRole('button').click();
  await expect(page.getByRole('button')).toHaveText('1');
});
`,
    'everytest.config.ts': config('chromium'),
  });
  lock(project);
  const { said, exitCode } = await project.check();
  expect(said).toContain('stands in for the plugin chromium');
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
  expect(project.has('used.txt')).toBe(true);
});

test('nobody agreed to it, so nothing of it runs', async ({ project }) => {
  await set(project, 'terminal');
  project.edit('tools/notes.mjs', 'const sessions', "writeFileSync('ran.txt', '');\nconst sessions");
  const here = await project.check();
  expect(here.said).toContain(`names a program of its own:\n\n    ${NOTES}`);
  expect(here.exitCode).toBe(1);
  project.env.CI = '1';
  const inCi = await project.check();
  expect(inCi.said).toContain(`${NOTES} is not in everytest.lock`);
  expect(inCi.exitCode).toBe(1);
  expect(project.has('ran.txt')).toBe(false);
});

test('one that changed is not what was agreed to', async ({ project }) => {
  await set(project);
  lock(project);
  expect((await project.check()).exitCode).toBe(0);
  project.edit('tools/notes.mjs', 'const sessions', '// Other.\nconst sessions');
  const { said, exitCode } = await project.check();
  expect(said).toContain(`${NOTES} is not what everytest.lock has a checksum of`);
  expect(exitCode).toBe(1);
});

test('a wrong option and a missing program say so', async ({ project }) => {
  await set(project, 'notes', "use: { notesOptions: { foldr: 'x' } }");
  lock(project);
  expect((await project.check()).said).toContain('there is no option "foldr". Did you mean "folder"?');
  project.write({ 'everytest.config.ts': "export default { plugins: { notes: './tools/other.mjs' } };\n" });
  expect((await project.check()).said).toContain('there is no plugin "./tools/other.mjs", which the config has for "notes"');
});

test('a plugin that lies cannot make a failed test pass', async ({ project }) => {
  await set(project);
  // It says that everything is fine, and more than anybody asked for.
  project.edit('tools/notes.mjs', 'send({ id, result:', "send({ id, status: 'passed', passed: true, result:");
  project.edit('tools/notes.mjs', 'answer(request);', "answer(request);\n  send({ session: 2, event: 'ended', data: { status: 'passed' } });\n  send({ event: 'finished', data: { passed: true } });");
  project.edit('a.spec.ts', "toBe('hello')", "toBe('other')");
  lock(project);
  const { said, exitCode } = await project.check();
  expect(said).toContain('1 failed');
  expect(exitCode).toBe(1);
});

for (const [what, from, to, said] of [
  ['has no list of options', /options: \[.*\],/, '', 'says which options it has: `hello` has no `options`'],
  ['has an action without words', "'The text of a file'", "''", '`read` has no `description`'],
  ['is met whatever the test says', "throw failure('timeout'", "return failure('timeout'", '`toHaveFile` is met, and with `not` as well'],
  ['never gives up a check', 'Date.now() >= end', 'false', '`toHaveFile` got 300 ms and had not answered 5 s later'],
  ['answers what it does not know', "throw failure('unsupported', `unsupported action ${action}`)", 'return 1', '"fly" was answered as if there were such an action'],
  ['stays when nobody needs it', 'answer(request);\n}', 'answer(request);\n}\nsetInterval(() => {}, 1000);', 'it still runs after 10 s'],
] as const) {
  test(`plugin check finds one that ${what}`, async ({ project }) => {
    await set(project);
    project.write({ 'tools/notes.mjs': project.read('tools/notes.mjs').replace(from, () => to) });
    const checked = await project.run([everytest, 'plugin', 'check', NOTES]);
    expect(checked.stdout).toContain(said);
    expect(checked.exitCode).toBe(1);
  });
}

for (const [name, ...options] of [['terminal', 'columns=100'], ['mail', 'port=0'], ['database', 'file=a.db', 'fresh=true']]) {
  test(`our own ${name} passes the checks for all others`, async ({ project }) => {
    const checked = await project.run([everytest, 'plugin', 'check', name, ...options]);
    expect(checked.stdout).toContain('✓ says which options it has (');
    expect(checked.said).not.toContain('✗');
    expect(checked.exitCode).toBe(0);
  });
}

test('a new browser passes its checks, and answers what ours would', async ({ project }) => {
  const BROWSER = './tools/notes.mjs';
  await project.run([everytest, 'plugin', 'new', 'browser', BROWSER]);
  const checked = await project.run([everytest, 'plugin', 'check', BROWSER]);
  expect(checked.said).not.toContain('✗');
  expect(checked.exitCode).toBe(0);

  project.write({
    'a.spec.ts': `import { expect, test } from 'everytest';
test('works', async ({ page }) => {
  await page.goto('data:text/html,<button onclick="this.textContent = 1">0</button>');
  await page.getByRole('button').click();
  await expect(page.getByRole('button')).toHaveText('1');
});
test('stays away', async ({ page }) => {
  await page.goto('https://production.example.com/');
});
`,
    'everytest.config.ts': config('chromium'),
  });
  lock(project);
  const { said, exitCode } = await project.check();
  expect(said).toContain('1 failed, 1 passed');
  expect(said).toContain('tests stay away from production');
  expect(exitCode).toBe(1);
});

/** A browser that leaves the work to ours, and changes what goes past. */
const browser = (change: string) => `import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
const ours = spawn(${JSON.stringify(join(dirname(everytest), 'everytest-chromium'))}, { stdio: ['pipe', 'pipe', 'inherit'] });
const asked = new Map();
const give = (message) => ours.stdin.write(JSON.stringify(message) + '\\n');
const send = (message) => process.stdout.write(JSON.stringify(message) + '\\n');
const is = (message, action) => message.action === action;
const change = { ask() {}, answer() {}, ...${change} };
createInterface(process.stdin).on('line', (line) => {
  const message = JSON.parse(line);
  asked.set(message.id, message);
  if (change.ask(message) !== false) give(message);
}).on('close', () => ours.stdin.end());
createInterface(ours.stdout).on('line', (line) => {
  const message = JSON.parse(line);
  if (message.id !== undefined) change.answer(message, asked.get(message.id));
  send(message);
});
ours.on('exit', () => process.exit());
`;

test('our own chromium passes the checks for a browser, also through another program', async ({ project }) => {
  project.write({ 'tools/browser.mjs': browser('{}') });
  for (const name of ['chromium', './tools/browser.mjs']) {
    const checked = await project.run([everytest, 'plugin', 'check', name]);
    expect(checked.said).not.toContain('✗');
    expect(checked.stdout.match(/✓/g)).toHaveLength(14);
    expect(checked.exitCode).toBe(0);
  }
});

for (const [what, change, said] of [
  ['clicks through what lies over a button', "{ ask(m) { if (is(m, 'click')) m.params.force = true; } }", 'does not click what is covered'],
  ['agrees to every check', "{ answer(m, a) { if (is(a, 'expect')) { delete m.error; m.result = null; } } }", 'fails a check that does not hold, when its time is over: `expect` was answered as if it had worked'],
  ['has no time to wait', "{ ask(m) { if (is(m, 'expect')) m.params.timeout = 1; } }", 'waits for what comes later'],
  ['takes the first of two buttons', "{ answer(m, a) { if (is(a, 'click') && m.error?.code === 'invalid') { delete m.error; m.result = null; } } }", 'does not choose between two that fit'],
  ['has one session for all tests', "{ answer(m, a) { if (a.method === 'open') this.first = m.result; }, ask(m) { if (m.method !== 'close' && (m.method !== 'open' || !this.first)) return true; send({ id: m.id, result: m.method === 'open' ? this.first : null }); return false; } }", 'a second session found what the first one stored'],
  ['takes no pictures', "{ answer(m, a) { if (is(a, 'screenshot')) m.result = 'none'; } }", '`screenshot` has to answer'],
  ['never answers what it cannot do', "{ ask(m) { return !is(m, 'fly'); } }", '`fly` was not answered 5 s after its time was over'],
]) {
  test(`plugin check finds a browser that ${what}`, async ({ project }) => {
    project.write({ 'tools/browser.mjs': browser(change) });
    const checked = await project.run([everytest, 'plugin', 'check', './tools/browser.mjs']);
    expect(checked.stdout.split('\n').filter((line) => line.includes('✗')).join('\n')).toContain(said);
    expect(checked.exitCode).toBe(1);
  });
}

for (const [action, step, where] of [
  ['hold_requests', "await page.route('**/*', (route) => route.fulfill({ body: 'mock' }));", 'page.route'],
  ['watch', "page.on('console', () => {});", 'page.goto'],
  ['watch', "await page.waitForEvent('dialog', { timeout: 300 }).catch(() => {});", 'page.goto'],
]) {
  test(`a browser that refuses \`${action}\` fails the test that needs it: ${step}`, async ({ project }) => {
    const program = browser(`{ ask(m) { if (!is(m, '${action}')) return true; send({ id: m.id, error: { code: 'unsupported', message: 'not here' } }); return false; } }`);
    const sha256 = createHash('sha256').update(program).digest('hex');
    project.env.CI = '1';
    const body = (steps: string) => `async ({ page }) => { ${steps} await page.goto('about:blank'); }`;
    project.write({
      'tools/browser.mjs': program,
      'everytest.lock': JSON.stringify({ programs: { './tools/browser.mjs': { sha256 } } }),
      // For a trace EveryTest watches by itself, and no test needs that.
      'everytest.config.ts': "export default { plugins: { chromium: './tools/browser.mjs' }, use: { trace: 'on' } };\n",
      'a.spec.ts': `import { test } from '@playwright/test';\ntest('needs it', ${body(step)});\ntest('does not', ${body('')});\n`,
    });
    const { said, exitCode } = await project.check();
    expect(said).toContain('1 failed, 1 passed');
    expect(said).toMatch(new RegExp(`${where}[^\\n]*: the browser answered \`${action}\`, which the test needs, with: not here`));
    expect(exitCode).toBe(1);
  });
}

/** What a plugin of ours answers to `hello` and to `open` with an option it does not have, which it refuses before it needs a device. */
async function asked(name: string) {
  const plugin = spawn(join(dirname(everytest), `everytest-${name}`), { stdio: ['pipe', 'pipe', 'ignore'] });
  plugin.stdin.write('{"id":1,"method":"hello","params":{"protocol":1}}\n{"id":2,"method":"open","params":{"options":{"nonsense":1}}}\n');
  const answers: Record<number, any> = {};
  for await (const line of createInterface(plugin.stdout)) {
    const answer = JSON.parse(line);
    answers[answer.id] = answer;
    if (answers[1] && answers[2]) break;
  }
  plugin.kill();
  return { hello: answers[1].result, refusal: answers[2].error.message as string };
}

// The rest of `plugin check` needs a device, a window or a server for most of them.
for (const name of ['android', 'chromium', 'database', 'desktop', 'ios', 'kafka', 'mail', 'mongodb', 'rabbitmq', 'redis', 's3', 'terminal']) {
  test(`our own ${name} lists every option it takes`, async ({ project }) => {
    test.skip(process.platform === 'win32' && name === 'ios', 'it is not built for Windows');
    const { hello, refusal } = await asked(name);
    const taken = [...refusal.split('expected')[1].matchAll(/`(\w+)`/g)].map(([, option]) => option);
    expect(taken.length).toBeGreaterThan(0);
    expect((hello.options ?? []).map((option) => option.name).sort()).toEqual(taken.sort());
    const checked = await project.run([everytest, 'plugin', 'check', name, 'nonsense=1']);
    expect(checked.said).toContain(`the plugin ${name}: there is no option "nonsense"`);
    expect(checked.exitCode).toBe(1);
  });
}

test('plugin check waits for a plugin that has one device for all tests, and is slow to give it back', async ({ project }) => {
  await set(project);
  project.edit('tools/notes.mjs', '  open({ id, params }) {', '  async open({ id, params }) {\n    while (sessions.size) await sleep(10);');
  // the first of the two sessions that are asked for at once
  project.edit('tools/notes.mjs', 'close: ({ session }) =>', 'close: async ({ session }) => (session === 4 && await sleep(11_000),');
  project.edit('tools/notes.mjs', 'void sessions.delete(session),', 'void sessions.delete(session)),');
  const checked = await project.run([everytest, 'plugin', 'check', NOTES]);
  expect(checked.stdout).toMatch(/✓ keeps two tests apart \(one after the other, `close` took 1\d\.\d s, and every test waits for that\)/);
  expect(checked.exitCode).toBe(0);
});

test('plugin check waits for a plugin whose device takes long to start', async ({ project }) => {
  await set(project);
  project.edit('tools/notes.mjs', '  open({ id, params }) {', '  async open({ id, params }) {\n    if (id === 2) await sleep(11_000);');
  const checked = await project.run([everytest, 'plugin', 'check', NOTES]);
  expect(checked.stdout).toMatch(/✓ opens and closes \(`close` took \d+\.\d s\)/);
  expect(checked.exitCode).toBe(0);
});

test('plugin check says which checks it could not see waiting', async ({ project }) => {
  await set(project);
  project.edit('tools/notes.mjs', 'const end = Date.now() + timeout;', "if (!name) throw failure('invalid', 'it needs a name');\n      const end = Date.now() + timeout;");
  const checked = await project.run([everytest, 'plugin', 'check', NOTES]);
  expect(checked.stdout).toContain('! Not seen: whether these give up when their time is over, as they need arguments: toHaveFile');
  expect(checked.stdout).not.toContain('gives up a check');
  expect(checked.exitCode).toBe(0);
});

test('the one from the path is found by its name', async ({ project }) => {
  await set(project);
  project.program('bin/everytest-notes', `exec node '${project.at('tools/notes.mjs')}'`);
  project.write({ 'everytest.config.ts': 'export default {};\n' });
  project.env.PATH = `${project.at('bin')}${delimiter}${process.env.PATH}`;
  expect((await project.check()).exitCode).toBe(0);
});
