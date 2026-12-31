// The environment and the input of a command can hold secrets, as can a password field, and reports get shared.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { everytest, expect, type Project, test, unzip } from '../project';

const SECRET = 'marked-value-4711';

// The value comes from outside, as a report shows the lines of the test that failed.
const SPEC = `import { test, expect } from 'everytest';
const secret = process.env.GIVEN!;
const env = { TOKEN: secret };
test.use({ trace: 'on' });
test('works', async ({ terminal }) => {
  const { stdout } = await terminal.exec(['sh', '-c', 'test "$TOKEN" = "$(cat)" && echo same'], { env, input: secret });
  expect(stdout).toBe('same\\n');
});
test('fails later', async ({ terminal }) => {
  await terminal.exec(['echo', 'the command'], { env, input: secret });
  await terminal.run(['echo', 'in a terminal'], { env });
  expect(1).toBe(2);
});
test('is not there', ({ terminal }) => terminal.exec(['no-such-program'], { env, input: secret }));
test('takes too long', ({ terminal }) => terminal.exec(['sleep', '20'], { env, input: secret, timeout: 200 }));
test('is not an object', ({ terminal }) => terminal.exec(['echo'], { env: secret as any }));
test('is not an object in a terminal', ({ terminal }) => terminal.run(['echo'], { env: secret as any }));
test('has another option', ({ terminal }) => terminal.exec(['echo'], { env, input: secret, wrong: 1 } as any));
`;

const STEPS = `await terminal.exec(['echo', 'the command'], { env: { TOKEN: process.env.GIVEN }, input: process.env.GIVEN });
await terminal.exec(['no-such-program'], { env: { TOKEN: process.env.GIVEN } });`;

function filesIn(folder: string): string[] {
  return readdirSync(folder).flatMap((name) => {
    const path = join(folder, name);
    return statSync(path).isDirectory() ? filesIn(path) : [path];
  });
}

const read = (path: string) =>
  path.endsWith('.zip') ? unzip(path) : readFileSync(path, 'utf8');

function start(project: Project) {
  project.write({ 'a.spec.ts': SPEC });
  project.env.GIVEN = SECRET;
}

for (const reporter of ['list', 'line', 'dot', 'github', 'json', 'junit']) {
  test(`${reporter} and the files of a run`, async ({ project }) => {
    start(project);
    const { said, exitCode } = await project.check(`--reporter=${reporter}`);
    expect(exitCode).toBe(1);
    expect(said).toContain('no-such-program');
    expect(said).not.toContain(SECRET);

    const files = [...filesIn(project.at('.everytest')), ...filesIn(project.at('test-results'))];
    const traces = files.filter((path) => path.endsWith('.zip'));
    expect(traces).toHaveLength(7);
    expect(traces.map(read).join()).toContain("terminal.exec([ 'echo', 'the command' ])");
    expect(files.filter((path) => read(path).includes(SECRET))).toEqual([]);
  });
}

test('what the environment calls a secret is not in the files of a run or their names', async ({ project }) => {
  project.write({
    'a.spec.ts': `import { test, expect } from 'everytest';
test.use({ trace: 'on' });
test('signs in with ' + process.env.SHOP_TOKEN, () => {
  console.log('it is ' + process.env.SHOP_TOKEN);
  expect(process.env.SHOP_TOKEN).toBe('another');
});`,
  });
  project.env.SHOP_TOKEN = SECRET;
  const { said, exitCode } = await project.check();
  expect(exitCode).toBe(1);
  expect(said).toContain('signs in with •••');
  expect(said).toContain('it is •••');
  expect(said).not.toContain(SECRET);

  const files = [...filesIn(project.at('.everytest')), ...filesIn(project.at('test-results'))];
  expect(files.filter((path) => path.endsWith('.zip'))).toHaveLength(1);
  expect(files.filter((path) => path.includes(SECRET) || read(path).includes(SECRET))).toEqual([]);
});

test('answers of the MCP server', async ({ project, terminal }) => {
  start(project);
  const call = (id: number, name: string, given: object) => ({ id, method: 'tools/call', params: { name, arguments: given } });
  const hello = { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'check', version: '1' } };
  const messages = [
    { id: 1, method: 'initialize', params: hello },
    { method: 'notifications/initialized' },
    call(2, 'run_tests', {}),
    call(3, 'try_steps', { code: STEPS, fixtures: ['terminal'] }),
  ];
  const input = messages.map((message) => `${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`).join('');
  const { stdout } = await terminal.exec([everytest, 'mcp'], { cwd: project.directory, env: project.env, input });
  const answers = stdout.trim().split('\n').map((line) => JSON.parse(line));
  const text = (id: number) => answers.find((answer) => answer.id === id).result.content[0].text;
  expect(text(2)).toMatch(/6 failed[^]*1 passed/);
  expect(text(3)).toContain("terminal.exec([ 'no-such-program' ]");
  expect(stdout).not.toContain(SECRET);
});

// What a test types into another field is there to be read.
const TYPES = `import { test, expect } from 'everytest';
test.use({ trace: 'on' });
test.beforeEach(async ({ page }) => {
  await page.goto('data:text/html,<input aria-label="Name"><input type="password" aria-label="Password"><p></p>');
});
test('fills it in', async ({ page }) => {
  await page.getByLabel('Name').fill(process.env.NAME!);
  await page.getByLabel('Password').fill(process.env.GIVEN!);
  await expect(page.getByLabel('Password')).toHaveValue('something else', { timeout: 200 });
});
test('types it, and the page shows it', async ({ page }) => {
  await page.evaluate(() => addEventListener('input', ({ target }) => (document.querySelector('p')!.textContent = (target as any).value)));
  await page.getByLabel('Password').pressSequentially(process.env.GIVEN!);
  console.log('typed', await page.getByLabel('Password').inputValue());
  await expect(page.locator('p')).toHaveText('nothing', { timeout: 200 });
});
`;

for (const runtime of [null, 'node']) {
  for (const reporter of ['list', 'json', 'junit', 'blob']) {
    test(`a password that a test types, ${reporter}${runtime ? ' in Node' : ''}`, async ({ project }) => {
      project.write({ 'a.spec.ts': TYPES });
      Object.assign(project.env, { GIVEN: SECRET, NAME: 'typed-by-ada', EVERYTEST_RUNTIME: runtime });
      const { said, exitCode } = await project.check(`--reporter=${reporter}`);
      expect(exitCode).toBe(1);
      expect(said).not.toContain(SECRET);

      const run = project.read('.everytest/last-run.json');
      expect(run).toContain("fill('typed-by-ada')");
      expect(run).toContain('toHaveValue() failed');
      expect(run).toContain('toHaveText() failed');
      const files = filesIn(project.directory).filter((path) => !path.endsWith('.spec.ts'));
      expect(files.filter((path) => read(path).includes(SECRET))).toEqual([]);
    });
  }
}

// Each value is known in another way: by its name, as `cy.env` gives it, and by the field it is typed into.
const CYPRESS = `it('has it by name', () => {
  cy.wrap({ token: Cypress.env('apiToken') }).should('have.property', 'token', 'another');
});
it('is given it', () => {
  cy.env(['given']).then(({ given }) => {
    throw new Error('not ' + given);
  });
});
it('types it', () => {
  cy.document().then((document) => {
    document.body.innerHTML = '<input id="name"><input id="password" type="password" oninput="document.querySelector(\\'p\\').textContent = value"><p></p>';
  });
  cy.get('#name').type('typed-by-ada');
  cy.get('#password').type(Cypress.env('word') + '{enter}');
  cy.get('p').should('have.text', 'nothing');
});
`;

for (const reporter of ['list', 'json', 'junit', 'blob']) {
  test(`secrets of a Cypress project, ${reporter}`, async ({ project }) => {
    project.write({
      'package.json': '{ "devDependencies": { "cypress": "15.21.2" } }',
      'cypress.config.js': 'module.exports = { e2e: { supportFile: false, defaultCommandTimeout: 200 } };',
      'cypress/e2e/a.cy.js': CYPRESS,
    });
    Object.assign(project.env, { CYPRESS_apiToken: `${SECRET}-a`, CYPRESS_given: `${SECRET}-b`, CYPRESS_word: `${SECRET}-c` });
    const { said, exitCode } = await project.check(`--reporter=${reporter}`);
    expect(exitCode).toBe(1);
    expect(said).not.toContain(SECRET);

    const run = project.read('.everytest/last-run.json');
    for (const text of ["to have property 'token' of 'another', but got '•••'", 'not •••', "but the text was '•••'"]) expect(run).toContain(text);
    const files = filesIn(project.directory).filter((path) => !path.endsWith('.cy.js'));
    expect(files.filter((path) => read(path).includes(SECRET))).toEqual([]);
  });
}
