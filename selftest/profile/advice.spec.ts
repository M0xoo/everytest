// Plants what makes a suite slow and asks what to change; a suite without it gets no advice.
import { cpus } from 'node:os';
import { type Project, everytest, expect, freePort, test } from '../project';

type Finding = { cause: string; place?: string; saves_ms: number; is_at_most: boolean; evidence: string; change: string };

const SERVER = `
import { createServer } from 'node:http';
const page = (body, script = '') => \`<!doctype html><title>app</title>\${body}<script>\${script}</script>\`;
const pages = {
  '/late-text': page('<p>-</p>', "setTimeout(() => (document.querySelector('p').textContent = 'done'), 300)"),
  '/plain': page('<button>Go</button><p>done</p>'),
  '/orders': page('<p>-</p>', "fetch('/api/orders?key=secret-key').then((answer) => answer.json()).then(() => (document.querySelector('p').textContent = 'done'))"),
  '/sign-in': page('<label>Name <input></label><label>Password <input type="password"></label><button>Sign in</button><p></p>',
    "document.querySelector('button').onclick = () => setTimeout(() => (document.querySelector('p').textContent = 'done'), 500)"),
};
createServer((request, response) => {
  if (request.url.startsWith('/api/orders')) return setTimeout(() => response.end('[]'), 700);
  response.setHeader('content-type', 'text/html');
  response.end(pages[request.url] ?? page('nothing'));
}).listen(process.env.PORT);
`;

/** Runs a suite that has to pass, and answers what would make it faster. */
async function findings(project: Project, specs: Record<string, string>, workers = 1): Promise<Finding[]> {
  const port = await freePort();
  const files = Object.entries(specs).map(([name, body]) => [name, `import { test, expect } from 'everytest';\n${body}\n`]);
  project.write({
    'server.mjs': SERVER,
    'everytest.config.ts': `export default { fullyParallel: true,
      webServer: { command: 'node server.mjs', port: ${port}, env: { PORT: '${port}' } }, use: { baseURL: 'http://localhost:${port}' } };`,
    ...Object.fromEntries(files),
  });
  const { said, exitCode } = await project.check(`-j${workers}`);
  expect(exitCode, said).toBe(0);
  const { stdout } = await project.run([everytest, 'profile', '--json']);
  expect(stdout).not.toContain('secret');
  return JSON.parse(stdout).findings;
}

/** The one finding about \`cause\`, with what it saves within 200 ms. */
function about(found: Finding[], cause: string, saves: number): Finding {
  const shown = JSON.stringify(found);
  const those = found.filter((finding) => finding.cause === cause);
  expect(those, shown).toHaveLength(1);
  expect(Math.abs(those[0].saves_ms - saves), shown).toBeLessThan(200);
  return those[0];
}

const times = (count: number, body: string) => `for (const n of [${Array.from({ length: count }, (_, n) => n)}]) test('no ' + n, ${body});`;
const isDone = `await expect(page.locator('p')).toHaveText('done');`;

test('a pause that goes on after the page is ready', async ({ project }) => {
  const body = `test('waits', async ({ page }) => {\n  await page.goto('/late-text');\n  await page.waitForTimeout(1500);\n  ${isDone}\n});`;
  const finding = about(await findings(project, { 'a.spec.ts': body }), 'fixed-pause', 1200);
  expect(finding).toMatchObject({ place: 'a.spec.ts:4', is_at_most: false });
  expect(finding.evidence).toContain('did not change any more after');
});

test('a pause that the test needs is left alone', async ({ project }) => {
  const body = `test('stays away', async ({ page }) => {
    await page.goto('/plain');
    await page.waitForTimeout(1000);
    await expect(page.getByText('error')).not.toBeVisible();
  });`;
  expect((await findings(project, { 'a.spec.ts': body })).filter(({ cause }) => cause === 'fixed-pause')).toEqual([]);
});

test('the same sign-in in every test', async ({ project }) => {
  const body = times(4, `async ({ page }) => {
    await page.goto('/sign-in');
    await page.getByLabel('Name').fill('ada');
    await page.getByLabel('Password').fill('secret');
    await page.getByRole('button').click();
    ${isDone}
    await page.goto('/plain');
  }`);
  const finding = about(await findings(project, { 'a.spec.ts': body }), 'same-sign-in', 1700);
  expect(finding.place).toBe('a.spec.ts:5');
  expect(finding.evidence).toContain('4 tests sign in');
});

test('a slow fixture that all tests set up again', async ({ project }) => {
  const body = `const slow = test.extend({ account: async ({ terminal }, use) => { await terminal.exec(['sleep', '0.6']); await use('ada'); } });
    for (const n of [1, 2, 3, 4]) slow('no ' + n, async ({ account }) => { expect(account).toBe('ada'); });`;
  const finding = about(await findings(project, { 'a.spec.ts': body }), 'slow-set-up', 1800);
  expect(finding.evidence).toContain('fixture "account" is set up 4 times');
});

test('a wait that always runs out', async ({ project }) => {
  const body = `test('goes on', async ({ page }) => {\n  await page.goto('/plain');\n  await page.getByRole('link').click({ timeout: 900 }).catch(() => {});\n});`;
  expect(about(await findings(project, { 'a.spec.ts': body }), 'wait-runs-out', 900).place).toBe('a.spec.ts:4');
});

test('a slow answer that many tests wait for', async ({ project }) => {
  const body = times(3, `async ({ page }) => { await page.goto('/orders'); ${isDone} }`);
  expect(about(await findings(project, { 'a.spec.ts': body }), 'slow-request', 2100).evidence).toContain('3 tests wait for /api/orders');
});

test('a long test at the end', async ({ project }) => {
  const long = `test('long', async ({ terminal }) => { await terminal.exec(['sleep', '3']); });`;
  // Long enough for both workers to get one of them.
  const short = times(2, `async () => { await new Promise((done) => setTimeout(done, 500)); }`);
  const found = await findings(project, { 'a.spec.ts': `${short}\n${long}` }, 2);
  expect(about(found, 'last-test', 1500).evidence).toContain('long');
});

test('a file whose tests run one after another while nothing else is left', async ({ project }) => {
  const pause = (ms: number) => `async () => { await new Promise((done) => setTimeout(done, ${ms})); }`;
  project.write({
    'everytest.config.ts': 'export default {};',
    'long.spec.ts': `import { test } from 'everytest';\n${times(4, pause(700))}`,
    'short.spec.ts': `import { test } from 'everytest';\n${times(1, pause(100))}`,
  });
  expect((await project.check('-j2')).exitCode).toBe(0);
  const told = JSON.parse((await project.run([everytest, 'profile', '--json'])).stdout);
  expect(told.end.file).toBe('long.spec.ts');
  const finding = about(told.findings, 'last-test', 1350);
  expect(finding.evidence).toContain('the tests of long.spec.ts ran one after another');
  expect(finding.change).toContain('--fully-parallel');
});

test('one worker on a computer that has room for more', async ({ project }) => {
  const processors = cpus().length;
  test.skip(processors < 4, 'half of the processors are not more than one worker');
  const body = `test('takes a second', async ({ terminal }) => { await terminal.exec(['sleep', '1']); });`;
  const files = Object.fromEntries(['a', 'b', 'c', 'd'].map((name) => [`${name}.spec.ts`, body]));
  const workers = Math.floor(processors / 2);
  const finding = about(await findings(project, files), 'few-workers', 4000 - Math.ceil(4 / workers) * 1000);
  expect(finding.change).toContain(`--workers ${workers}`);
});

test('a healthy suite gets no advice', async ({ project }) => {
  const body = times(6, `async ({ page }) => { await page.goto('/plain'); await page.getByRole('button').click(); ${isDone} }`);
  expect(await findings(project, { 'a.spec.ts': body }, 2)).toEqual([]);
  expect((await project.run([everytest, 'profile'])).stdout).toContain('Nothing found that would make this run much faster');
});
