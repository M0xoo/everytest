// What can be tested: pages, APIs, databases and programs. The examples have to pass, and tests that are wrong to fail.
import { join } from 'node:path';
import { expect, freePort, Project, test } from '../project';

const example = (project: Project, name: string) => project.copy(join(__dirname, '../../examples', name));

const isWindows = process.platform === 'win32';

for (const [name, count] of [
  // the plugin for Firefox is not for Windows yet
  ['pages', isWindows ? 2 : 4],
  ['database', isWindows ? 5 : 6],
  ['terminal', 11],
] as const) {
  test(`the example for ${name}`, async ({ project }) => {
    test.skip(isWindows && name === 'terminal', 'it is about the shells of other systems');
    example(project, name);
    const { stdout, exitCode } = await project.check(...(isWindows ? ['-G', 'waits for what a program writes'] : []));
    expect(stdout).toContain(`\n  ${count} passed (`);
    expect(exitCode).toBe(0);
  });
}

test('what the terminals of Windows have of their own', async ({ project }) => {
  test.skip(process.platform !== 'win32', 'these are its shells');
  project.copy(join(__dirname, 'suites/windows-terminal'));
  const { stdout, exitCode } = await project.check();
  expect(stdout).toContain('\n  7 passed (');
  expect(exitCode).toBe(0);
});

test('the example for an API', async ({ project }) => {
  example(project, 'api');
  const port = String(await freePort());
  for (const file of ['everytest.config.ts', 'server.mjs', 'todos.spec.ts']) {
    project.write({ [file]: project.read(file).replaceAll('4311', port) });
  }
  const { stdout, exitCode } = await project.check();
  expect(stdout).toContain('\n  4 passed (');
  expect(exitCode).toBe(0);
});

/** Every one of these is wrong about what is there, and has to be told so. */
const WRONG = {
  page: [
    ["await page.setContent('<h1>One</h1>'); await expect(page.locator('h1')).toHaveText('Two');", "Expected: 'Two'\n    Received: 'One'"],
    ["await page.setContent('<h1>One</h1>'); await expect(page.locator('h1')).not.toBeVisible();", 'expect(page.locator(\'h1\')).not.toBeVisible() failed'],
    ["await page.setContent('<p>a</p><p>b</p>'); await page.locator('p').click();", '2 elements'],
    ["await page.setContent('<button disabled>Go</button>'); await page.locator('button').click();", 'disabled'],
    ["await page.goto('http://127.0.0.1:1/');", "page.goto('http://127.0.0.1:1/'): net::ERR_"],
  ],
  request: [
    ["await expect(await request.get(url + '/missing')).toBeOK();", '404'],
    ["expect(await (await request.get(url)).json()).toEqual({ id: 2 });", 'Expected: { id: 2 }\n    Received: { id: 1 }'],
    ["await request.get(url + '/slow', { timeout: 200 });", '200ms'],
    ["await request.get('http://127.0.0.1:1/');", '127.0.0.1:1'],
  ],
  database: [
    ["await database.run('CREATE TABLE a (n INTEGER)'); await expect(database.table('a')).toContainRow({ n: 1 });", 'toContainRow() failed'],
    ["await database.run('CREATE TABLE a (n INTEGER)'); await database.insert('a', { n: 1 }); await expect(database.table('a')).toBeEmpty();", 'toBeEmpty() failed'],
    ["await database.query('SELECT * FROM missing').rows();", 'no such table: missing'],
  ],
  terminal: [
    ["await terminal.run('echo one'); await expect(terminal.getByText('two')).toBeVisible();", "getByText('two')"],
    ["await terminal.run('exit 3'); await terminal.waitForExit(); await expect(terminal).toHaveExitCode(0);", 'Expected: 0\n    Received: 3'],
    ["await terminal.run('no-such-program'); expect(await terminal.waitForExit()).toBe(0);", `Received: ${process.platform === 'win32' ? 1 : 127}`],
  ],
};

for (const [fixture, cases] of Object.entries(WRONG)) {
  test(`wrong tests of ${fixture === 'request' ? 'an API' : `a ${fixture}`} fail, and say why`, async ({ project }) => {
    const server = `import { createServer } from 'node:http';
let url = '';
test.beforeAll(async () => {
  const server = createServer((request, response) => {
    if (request.url !== '/slow') response.writeHead(request.url === '/' ? 200 : 404).end('{"id":1}');
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  url = \`http://127.0.0.1:\${(server.address() as any).port}\`;
});\n`;
    const tests = cases.map(([code], index) => `test('wrong ${index}', async ({ ${fixture} }) => { ${code} });\n`);
    // On a busy machine a shell alone takes seconds to end.
    const actionTimeout = fixture === 'terminal' ? 15_000 : 1000;
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';\n${fixture === 'request' ? server : ''}${tests.join('')}`,
      'everytest.config.ts': `export default { timeout: 20_000, expect: { timeout: 1000 }, use: { actionTimeout: ${actionTimeout} } };`,
    });
    const { stdout } = await project.check();
    expect(stdout).toContain(`\n  ${cases.length} failed (`);
    const reports = stdout.split(/\n  ✗ a\.spec\.ts:\d+ › wrong \d+\n/).slice(1);
    for (const [index, [, reason]] of cases.entries()) expect.soft(reports[index]).toContain(reason);
  });
}
