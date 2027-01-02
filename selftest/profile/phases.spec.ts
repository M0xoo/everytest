// Every action says what its time went on. The causes here are planted, so it is known what it has to say.
import { chmodSync, readdirSync } from 'node:fs';
import { delimiter } from 'node:path';
import { expect, freePort, type Project, test, unzip } from '../project';
import { phasesOf, type Ran, spent } from './spent';

/** A kind may be this much shorter or longer than what was planted, in milliseconds. */
const [LESS, MORE] = [30, 200];

const SERVER = `
import { createServer } from 'node:http';
const page = (body, script = '') => \`<!doctype html><title>app</title>\${body}<script>\${script}</script>\`;
const pages = {
  '/plain': page('<button>Go</button>'),
  '/answers': page('<p>-</p>', "fetch('/late').then((answer) => answer.text()).then(() => (document.querySelector('p').textContent = 'done'))"),
  '/covered': page('<button>Go</button><div id="veil" class="busy" title="typed-secret" style="position:fixed;inset:0">typed-secret</div>',
    "setTimeout(() => document.querySelector('#veil').remove(), 400)"),
  '/disabled': page('<button disabled>Go</button>', "setTimeout(() => (document.querySelector('button').disabled = false), 400)"),
  '/fonts': page('<p>-</p>', \`setTimeout(() => {
    document.head.insertAdjacentHTML('beforeend', '<style>@font-face { font-family: late; src: url(/late) } p { font-family: late }</style>');
    document.querySelector('p').id = 'styled';
  }, 300)\`),
  '/busy': page('<input>', \`for (const type of ['input', 'keydown']) document.querySelector('input').addEventListener(type, () => {
    for (const end = performance.now() + 400; performance.now() < end; );
  })\`),
  '/leaves': page('<h1>Cart</h1>', "setTimeout(() => (location.href = '/arrived'), 700)"),
  '/arrived': page('<h1>Order placed</h1>'),
  '/missing': page('<main></main>', "setTimeout(() => (document.querySelector('main').innerHTML = '<button>Go</button>'), 400)"),
};
createServer((request, response) => {
  if (request.url === '/late') return setTimeout(() => response.end('late'), 800);
  response.setHeader('content-type', 'text/html');
  response.end(pages[request.url] ?? page('nothing'));
}).listen(process.env.PORT);
`;

/** Runs one test, which has to pass, and answers what is known about it. */
async function run(project: Project, body: string, before = ''): Promise<Ran> {
  const port = await freePort();
  project.write({
    'server.mjs': SERVER,
    'everytest.config.ts': `export default { webServer: { command: 'node server.mjs', port: ${port}, env: { PORT: '${port}' } },
      use: { baseURL: 'http://localhost:${port}' } };`,
    'a.spec.ts': `import { test as base, expect } from 'everytest';\nconst test = base;\n${before}\n${body}\n`,
  });
  const { said, exitCode } = await project.check('-j1');
  expect(exitCode, said).toBe(0);
  const [ran] = project.lastRun().tests;
  return ran;
}

/** Whether the planted time went on `kind`, and all of the test's time on something. */
function check(ran: Ran, kind: string, planted: number) {
  const sums = spent(ran);
  const shown = JSON.stringify(sums);
  expect(sums[kind], shown).toBeGreaterThan(planted - LESS);
  expect(sums[kind], shown).toBeLessThan(planted + MORE);
  const total = Object.values(sums).reduce((all, ms) => all + ms, 0);
  expect(Math.abs(total - ran.duration), shown).toBeLessThan(0.5);
  expect(sums.unexplained ?? 0, shown).toBeLessThan(20 + ran.duration * 0.02);
}

const click = (path: string) =>
  `test('clicks', async ({ page }) => { await page.goto('${path}'); await page.getByRole('button').click(); });`;

test('an app that answers after 800 ms', async ({ project }) => {
  const body = `test('waits', async ({ page }) => { await page.goto('/answers'); await expect(page.locator('p')).toHaveText('done'); });`;
  const ran = await run(project, body);
  check(ran, 'request', 800);
  expect(phasesOf(ran).find(({ kind }) => kind === 'request')!.detail).toBe('/late');
});

for (const [path, kind] of [['/covered', 'covered'], ['/disabled', 'enabled'], ['/missing', 'find']]) {
  test(`a button that is ${path.slice(1)} for 400 ms`, async ({ project }) => {
    const ran = await run(project, click(path));
    check(ran, kind, 400);
    const step = ran.steps.find(({ title }) => title.includes('click'))!;
    expect(step.location).toMatchObject({ line: 4 });
    if (kind === 'covered') {
      expect(phasesOf(step).find((phase) => phase.kind === kind)!.detail).toBe('div#veil.busy');
      expect(JSON.stringify(phasesOf(ran))).not.toContain('typed-secret');
    }
  });
}

test('a page that goes elsewhere after 700 ms, while a check waits', async ({ project }) => {
  const body = `test('arrives', async ({ page }) => { await page.goto('/leaves'); await expect(page.locator('h1')).toHaveText('Order placed'); });`;
  check(await run(project, body), 'condition', 700);
});

test('a wait that runs out', async ({ project }) => {
  const body = `test('goes on', async ({ page }) => {
    await page.goto('/plain');
    await page.getByRole('link').click({ timeout: 500 }).catch(() => {});
  });`;
  const ran = await run(project, body);
  check(ran, 'limit', 500);
  expect(phasesOf(ran).find(({ kind }) => kind === 'limit')!.detail).toBe('find');
});

for (const [name, sleep] of [
  ['page.waitForTimeout()', 'await page.waitForTimeout(1000)'],
  ['a timer', 'await new Promise((done) => setTimeout(done, 1000))'],
]) {
  test(`a sleep of 1 s with ${name}`, async ({ project }) => {
    check(await run(project, `test('sleeps', async ({ page }) => { await page.goto('/plain'); ${sleep}; });`), 'sleep', 1000);
  });
}

for (const [name, input] of [['typed into', `fill('a')`], ['given a key', `press('Shift')`]]) {
  test(`a page that is busy for 400 ms when it is ${name}`, async ({ project }) => {
    check(await run(project, `test('types', async ({ page }) => { await page.goto('/busy'); await page.locator('input').${input}; });`), 'handle', 400);
  });
}

/** Begins an animation that takes 600 ms, and clicks what it changes. */
const animated = (style: string, value: string) => `test('clicks', async ({ page }) => {
  await page.goto('/plain');
  await page.getByRole('button').evaluate((button) => {
    button.style.transition = 'all 600ms linear';
    getComputedStyle(button).${style};
    button.style.${style} = '${value}';
  });
  await page.getByRole('button').click();
});`;

test('a button that slides for 600 ms is what the app does', async ({ project }) => {
  const sums = spent(await run(project, animated('transform', 'translate(200px, 100px)')));
  // The first look cannot tell yet whether it moves.
  expect(sums.still, JSON.stringify(sums)).toBeGreaterThan(450);
  expect(sums.still, JSON.stringify(sums)).toBeLessThan(700);
});

test('a button that a script moves for 600 ms is what the app does', async ({ project }) => {
  const body = `test('clicks', async ({ page }) => {
    await page.goto('/plain');
    await page.getByRole('button').evaluate((button) => {
      const start = performance.now();
      const step = () => {
        const part = Math.min((performance.now() - start) / 600, 1);
        button.style.marginLeft = part * 200 + 'px';
        if (part < 1) requestAnimationFrame(step);
      };
      step();
    });
    await page.getByRole('button').click();
  });`;
  const sums = spent(await run(project, body));
  expect(sums.still, JSON.stringify(sums)).toBeGreaterThan(450);
  expect(sums.still, JSON.stringify(sums)).toBeLessThan(700);
});

test('an animation that moves nothing is not the time of the app', async ({ project }) => {
  const ran = await run(project, animated('borderRadius', '9px'));
  const sums = spent(ran);
  expect(sums.notice, JSON.stringify(sums)).toBeGreaterThan(450);
  expect(sums.still ?? 0, JSON.stringify(sums)).toBe(0);
  expect(phasesOf(ran).some(({ kind, detail }) => kind === 'notice' && detail?.startsWith('border'))).toBe(true);
});

test('a font that EveryTest waits for is its own time', async ({ project }) => {
  const body = `test('measures', async ({ page }) => {
    await page.goto('/fonts');
    await page.locator('#styled').waitFor();
    await page.evaluate(() => document.title);
  });`;
  const ran = await run(project, body);
  check(ran, 'notice', 400);
  expect(phasesOf(ran).some(({ kind, detail }) => kind === 'notice' && detail === 'fonts')).toBe(true);
  expect(spent(ran).handle ?? 0).toBeLessThan(100);
});

test('a pause between two tries is not the time of the app', async ({ project }) => {
  const body = `test('polls', async () => {
    const ready = Date.now() + 100;
    await expect.poll(() => Date.now() > ready, { intervals: [800] }).toBe(true);
  });`;
  check(await run(project, body), 'notice', 800);
});

test('a slow fixture', async ({ project }) => {
  const before = `const slow = test.extend({ account: async ({ terminal }, use) => {
    await terminal.exec(['sleep', '0.6']);
    await use('ada');
  } });`;
  const ran = await run(project, `slow('signs in', async ({ account }) => { expect(account).toBe('ada'); });`, before);
  check(ran, 'handle', 600);
  const fixture = phasesOf(ran).find(({ detail }) => detail === 'fixture "account"')!;
  expect(fixture.ms).toBeGreaterThan(600 - LESS);
  expect(fixture.ms).toBeLessThan(600 + MORE);
});

test('a slow answer to a request', async ({ project }) => {
  check(await run(project, `test('asks', async ({ request }) => { await request.get('/late'); });`), 'request', 800);
});

test('a program that is ready after 800 ms', async ({ project }) => {
  const body = `test('waits', async ({ terminal }) => {
    await terminal.run('sleep 0.8; echo ready');
    await expect(terminal.getByText('ready')).toBeVisible();
  });`;
  check(await run(project, body), 'condition', 800);
});

test.describe('a plugin of somebody else', () => {
  const install = (project: Project, phases: string) => {
    project.write({
      'bin/everytest-odd': `#!/usr/bin/env node
require('node:readline').createInterface({ input: process.stdin }).on('line', (line) => {
  const { id, method } = JSON.parse(line);
  const answer = (more, after = 0) => setTimeout(() => console.log(JSON.stringify({ id, ...more })), after);
  if (method === 'hello') answer({ result: { name: 'odd', version: '1', protocol: 1, actions: [{ name: 'work', kind: 'act', description: '' }] } }, 200);
  else if (method === 'call') answer({ result: null, ${phases} }, 500);
  else answer({ result: 1 }, method === 'open' ? 300 : 0);
});
`,
    });
    chmodSync(project.at('bin/everytest-odd'), 0o755);
    project.env.PATH = `${project.at('bin')}${delimiter}${process.env.PATH}`;
  };
  const body = `test('works', async ({ odd }) => { await odd.work(); });`;

  test('that says nothing shows the whole time', async ({ project }) => {
    install(project, '');
    const sums = spent(await run(project, body));
    expect(sums.unexplained).toBeGreaterThan(500 - LESS);
    expect(sums.unexplained).toBeLessThan(500 + MORE);
  });

  test('that says what it did is believed', async ({ project }) => {
    install(project, `phases: [{ kind: 'request', at: 0, ms: 500, detail: 'orders' }]`);
    const ran = await run(project, body);
    check(ran, 'request', 500);
    expect(spent(ran).start).toBeGreaterThan(500 - LESS);
    expect(phasesOf(ran).find(({ kind }) => kind === 'request')!.detail).toBe('orders');
  });

  test('that got no answer from the app says so where the test fails, and in the trace', async ({ project }) => {
    install(project, `phases: [{ kind: 'handle', at: 0, ms: 500, detail: 'the app did not answer in time' }]`);
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';\ntest('works', async ({ odd }) => { await odd.work(); expect(1).toBe(2); });`,
      'everytest.config.ts': `export default { use: { trace: 'on' } };`,
    });
    const { said, exitCode } = await project.check();
    expect(exitCode).toBe(1);
    expect(said).toMatch(/✓ odd\.work\(\) \d+ms, the app did not answer in time/);
    const [trace] = readdirSync(project.directory, { recursive: true, encoding: 'utf8' }).filter((file) => file.endsWith('trace.zip'));
    expect(unzip(project.at(trace))).toContain('"message":"the app did not answer in time"');
  });
});
