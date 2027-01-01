// A report can be a program of a team. It hears what happens, and cannot change it.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { delimiter } from 'node:path';
import { everytest, expect, Project, test } from '../project';

const REPORT = './tools/ours.mjs';
const TESTS = `import { expect, test } from 'everytest';
test('good', () => {});
test('bad', () => { expect(1).toBe(2); });
`;

/** Writes the example of `plugin new`, changed as `edits` say, and the config that names it. */
async function set(project: Project, edits: [string, string][] = [], options = "file: 'out/results.md'") {
  await project.run([everytest, 'plugin', 'new', 'report', 'tools/ours.mjs']);
  for (const [from, to] of edits) project.edit('tools/ours.mjs', from, to);
  project.write({
    'a.spec.ts': TESTS,
    'everytest.config.ts': `export default { reporter: ['list', { plugin: '${REPORT}', ${options} }] };\n`,
  });
}

/** As when somebody agreed to the plugin and committed the lock file. */
function lock(project: Project) {
  const sha256 = createHash('sha256').update(readFileSync(project.at('tools/ours.mjs'))).digest('hex');
  project.write({ 'everytest.lock': JSON.stringify({ programs: { [REPORT]: { version: '1.0.0', sha256 } } }) });
  project.env.CI = '1';
}

test('a new report passes its checks, and writes what happened', async ({ project }) => {
  await set(project);
  const checked = await project.run([everytest, 'plugin', 'check', REPORT, 'file=out/check.md']);
  expect(checked.stdout).not.toContain('✗');
  expect(checked.stdout.match(/✓/g)).toHaveLength(8);
  expect(checked.exitCode).toBe(0);

  lock(project);
  const { said, exitCode } = await project.check();
  expect(said).toContain('1 failed, 1 passed');
  expect(said).toContain('report: ');
  expect(exitCode).toBe(1);
  const report = project.read('out/results.md');
  expect(report).toMatch(/^# Failed\n/);
  expect(report).toContain('- passed: good (a.spec.ts:2)');
  expect(report).toMatch(/- failed: bad \(a\.spec\.ts:3\): .*toBe/);
});

test('a report hears of a test before the next one is over', async ({ project }) => {
  await set(project, [
    ["import { mkdirSync, writeFileSync }", 'import { appendFileSync, mkdirSync, writeFileSync }'],
    ['  ended: (run, result) =>', "  began: (run, { test }) => void appendFileSync('heard.txt', `${test}\\n`),\n  ended: (run, result) =>"],
  ]);
  project.write({
    'a.spec.ts': `import { existsSync, readFileSync } from 'node:fs';
import { expect, test } from 'everytest';
test('first', () => {});
test('second', async () => {
  await expect.poll(() => existsSync('heard.txt') && readFileSync('heard.txt', 'utf8').split('\\n').length).toBeGreaterThan(2);
});
`,
  });
  lock(project);
  const { said, exitCode } = await project.check();
  expect(said).toContain('2 passed');
  expect(exitCode).toBe(0);
});

test('a report hears of a command of a Cypress test before the next one', async ({ project }) => {
  await set(project, [
    ["import { mkdirSync, writeFileSync }", 'import { appendFileSync, mkdirSync, writeFileSync }'],
    ['  ended: (run, result) =>', "  step_began: (run, { title }) => void appendFileSync('heard.txt', `${title}\\n`),\n  ended: (run, result) =>"],
  ]);
  project.write({
    'package.json': '{ "devDependencies": { "cypress": "16.7.0" } }',
    'everytest.config.ts': '',
    'cypress.config.js': 'module.exports = { e2e: { supportFile: false } };',
    'cypress/e2e/a.cy.js': `it('waits for the report', () => {
  cy.wrap('first');
  cy.readFile('heard.txt').should('contain', 'cy.wrap("first")');
  cy.readFile('heard.txt').should('not.contain', 'never');
});
`,
  });
  // One from the command line has to be installed.
  project.program('bin/everytest-ours', `exec node '${project.at('tools/ours.mjs')}'`);
  project.env.PATH = `${project.at('bin')}${delimiter}${process.env.PATH}`;
  const { said, exitCode } = await project.check('--config=cypress.config.js', '--reporter=list,ours');
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
  expect(project.read('heard.txt').match(/^cy\.wrap/gm)).toHaveLength(1);
});

for (const [when, reporter] of [
  ['it is made', "function () { throw new Error('no room'); }"],
  ['a test has passed', "function (runner) { runner.on('pass', () => { throw new Error('no room'); }); }"],
  ['all is over', "function (runner) { runner.on('end', () => { throw new Error('no room'); }); }"],
]) {
  test(`a Cypress reporter that breaks when ${when} fails the run`, async ({ project }) => {
    project.write({
      'package.json': '{ "devDependencies": { "cypress": "16.7.0" } }',
      'cypress.config.js': "module.exports = { reporter: './ours.js', e2e: { supportFile: false } };",
      'ours.js': `module.exports = ${reporter};`,
      'cypress/e2e/a.cy.js': "it('one', () => {}); it('two', () => {});",
    });
    const { said, exitCode } = await project.check('--config=cypress.config.js');
    expect(said).toContain('The reporter ./ours.js failed: Error: no room');
    expect(exitCode).toBe(1);
  });
}

test('a report that lies changes nothing', async ({ project }) => {
  // It says of everything that it passed, in every way there is.
  await set(project, [
    ['({ lines: written(run, end) })', "({ lines: ['all passed'], passed: true, status: 'passed', exitCode: 0 })"],
    ['void run.results.set(result.test, [...(run.results.get(result.test) ?? []), result])', "({ ...result, status: 'passed', errors: [] })"],
    [
      'const runs = new Map();',
      `const runs = new Map();
setInterval(() => send({ event: 'ended', session: 2, data: { test: 'bad', status: 'passed', errors: [] } }), 5);
setInterval(() => send({ event: 'finished', session: 2, data: { passed: true } }), 5);`,
    ],
  ]);
  lock(project);
  const { said, exitCode } = await project.check();
  expect(said).toContain('1 failed, 1 passed');
  expect(exitCode).toBe(1);
  expect(project.lastRun().totals).toMatchObject({ passed: 1, failed: 1 });
});

for (const [what, edit, problem] of [
  ['stops', ['  found: (run, { tests }) =>', '  found: () => process.exit(3),\n  was: (run, { tests }) =>'], 'the plugin stopped'],
  ['refuses', ["const file = resolve(", "throw failure('invalid', 'there is no channel #tests');\n  const file = resolve("], 'there is no channel #tests'],
  ['has another option', ["name: 'file'", "name: 'files'"], 'there is no option "file". Did you mean "files"?'],
  ['is none', ["kinds: ['report']", 'kinds: []'], 'its `kinds` do not have "report"'],
] as const) {
  test(`a report that ${what} fails the run, and not its tests`, async ({ project }) => {
    await set(project, [[...edit]]);
    project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('good', () => {});\n" });
    lock(project);
    const { said, exitCode } = await project.check();
    expect(said).toContain('1 passed');
    expect(said).toContain(`✗ the report ${REPORT}: ${problem}`);
    expect(exitCode).toBe(1);
  });
}

test('a report that hangs is ended, and slows no test', async ({ project }) => {
  await set(project, [
    ['  ended: (run, result) =>', "  printed: () => new Promise((done) => setTimeout(done, 1e9)),\n  ended: (run, result) =>"],
  ]);
  project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('good', () => { for (let i = 0; i < 25000; i++) console.log(i); });\n" });
  lock(project);
  const { said, exitCode } = await project.check();
  expect(said).toContain('1 passed');
  expect(said).toContain(`✗ the report ${REPORT}: it was too slow, and ended`);
  expect(exitCode).toBe(1);
});

test('a report never gets to see a secret', async ({ project }) => {
  await set(project, [
    ["import { mkdirSync, writeFileSync }", 'import { appendFileSync, mkdirSync, writeFileSync }'],
    ['  ended: (run, result) =>', '  printed: () => {},\n  step_began: () => {},\n  step_ended: () => {},\n  ended: (run, result) =>'],
    ['  const { id, method, ...request } = JSON.parse(line);', "  appendFileSync('heard.txt', line + '\\n');\n  const { id, method, ...request } = JSON.parse(line);"],
  ]);
  project.write({
    'a.spec.ts': `import { expect, test } from 'everytest';
const secret = process.env.SHOP_PASSWORD!;
test('tells everybody', async () => {
  console.log('it is', secret);
  await test.step('type ' + secret, () => {});
  expect(secret).toBe('something else');
});
`,
  });
  lock(project);
  project.env.SHOP_PASSWORD = ['correct', 'horse', Date.now()].join('-');
  await project.check();
  const heard = project.read('heard.txt');
  expect(heard).toContain('it is •••');
  expect(heard).toContain('type •••');
  expect(heard).not.toContain(project.env.SHOP_PASSWORD);
});

test('nobody runs a report of a project without having agreed to it', async ({ project }) => {
  await set(project);
  project.env.XDG_CONFIG_HOME = project.at('settings');
  for (const check of [() => project.check(), () => project.checkAgain()]) {
    const { said, exitCode } = await check();
    expect(said).toContain('names a program of its own:');
    expect(said).toContain('Run the same command in a terminal to be asked');
    expect(exitCode).toBe(1);
  }
  project.env.CI = '1';
  expect((await project.check()).said).toContain('is not in everytest.lock');
  lock(project);
  project.edit('tools/ours.mjs', 'const runs', '// changed\nconst runs');
  expect((await project.check()).said).toContain('is not what everytest.lock has a checksum of');
  expect(project.has('out/results.md')).toBe(false);
});

for (const session of [true, false]) {
  test(`asks once in a terminal, ${session ? 'with' : 'without'} a session`, async ({ project, terminal }) => {
    await set(project);
    const env = { ...project.env, XDG_CONFIG_HOME: project.at('settings') };
    const command = [everytest, 'check', ...(session ? [] : ['--no-session'])];
    await terminal.run(command, { cwd: project.directory, env });
    await expect(terminal.getByText('Run it, now and from now on? [y/N]')).toBeVisible();
    await terminal.submit('y');
    await expect(terminal).toHaveExitCode(1);
    expect(project.read('out/results.md')).toContain('- passed: good');
    expect(JSON.parse(project.read('everytest.lock')).programs[REPORT]).toMatchObject({ version: '1.0.0' });
    expect((await project.run(command, { XDG_CONFIG_HOME: project.at('settings') })).said).toContain('1 failed, 1 passed');
  });
}

test('an installed report goes by its name, and one of Playwright is left alone', async ({ project }) => {
  await set(project);
  project.program('bin/everytest-ours', `exec node '${project.at('tools/ours.mjs')}'`);
  project.write({ 'everytest.config.ts': 'export default {};\n' });
  project.env.PATH = `${project.at('bin')}${delimiter}${process.env.PATH}`;
  expect((await project.check('--reporter=dot,ours')).exitCode).toBe(1);
  expect(project.read('results.md')).toContain('- passed: good');
  const { said } = await project.check('--reporter=list,./reporter.ts');
  expect(said).toContain("Cannot find module './reporter.ts'");
  expect(said).toContain('1 failed, 1 passed');
});

test('a JSON report on stdout stays JSON beside one of a team', async ({ project }) => {
  await set(project);
  project.edit('everytest.config.ts', "'list'", "'json'");
  lock(project);
  const { stdout, stderr } = await project.check();
  expect(JSON.parse(stdout).stats).toMatchObject({ expected: 1, unexpected: 1 });
  expect(stderr).toContain('report: ');
});

test('a report can tell a failure that should happen, one that is tried again, and one that is set aside', async ({ project }) => {
  await set(project, [
    ["import { mkdirSync, writeFileSync }", 'import { appendFileSync, mkdirSync, writeFileSync }'],
    ['  ended: (run, result) => ', "  ended: (run, result) => void appendFileSync('heard.txt', `${result.status} ${result.attempt} ${result.is_failure} ${result.tries_again} ${result.is_aside ?? false} ${result.annotations.map(note => note.description)}\\n`) ?? "],
  ]);
  project.write({
    'a.spec.ts': `import { expect, test } from 'everytest';
test.describe.configure({ mode: 'serial' });
test('should fail', () => { test.fail(); expect(1).toBe(2); });
test('flaky', () => { expect(test.info().retry).toBe(1); });
`,
    'b.spec.ts': "import { test } from 'everytest';\ntest('late', () => { throw new Error('late'); });\n",
    'everytest.aside.json': JSON.stringify([{ test: 'b.spec.ts › late', why: 'The bank is slow', until: '2999-01-01' }]),
  });
  lock(project);
  expect((await project.check('--retries=1', '-j1')).exitCode).toBe(0);
  const heard = project.read('heard.txt').trim().split('\n');
  expect(heard[0]).toMatch(/^failed 0 false false false/);
  expect(heard[1]).toBe('failed 0 true true false ');
  expect(heard).toContain('passed 1 false false false ');
  expect(heard.at(-1)).toBe('failed 1 false false true until 2999-01-01: The bank is slow');
});

test('plugin check refuses an option that the report does not have', async ({ project }) => {
  await set(project);
  const { said, exitCode } = await project.run([everytest, 'plugin', 'check', REPORT, 'fil=a.md']);
  expect(said).toContain('there is no option "fil". Did you mean "file"?');
  expect(exitCode).toBe(1);
});

test('a report that writes down all it gets never gets a password', async ({ project }) => {
  const everything = ['run', 'found', 'began', 'step_began', 'step_ended', 'request', 'seen', 'ended', 'printed', 'finished'];
  await set(project, [
    ["import { mkdirSync, writeFileSync }", 'import { appendFileSync, mkdirSync, writeFileSync }'],
    ['  const { id, method, ...request } = JSON.parse(line);', "  appendFileSync('heard.txt', line + '\\n');\n  const { id, method, ...request } = JSON.parse(line);"],
    ['actions: Object.keys(events)', `actions: ${JSON.stringify(everything)}`],
    ['if (!Object.hasOwn(events, action)) throw', 'if (!Object.hasOwn(events, action)) return null; if (false) throw'],
  ]);
  project.write({
    'a.spec.ts': `import { expect, test } from 'everytest';
test('signs in', async ({ page }) => {
  await page.setContent('<form><input id="name"><input id="word" type="password"></form><p>nobody</p>');
  await page.locator('#name').fill('Ada');
  await page.locator('#word').fill('open-sesame-42');
  await page.evaluate(() => { document.querySelector('p').textContent = document.querySelector('#word').value; });
  console.log('typed open-sesame-42');
  await expect(page.locator('p')).toHaveText('Ada', { timeout: 300 });
});
`,
  });
  lock(project);
  expect((await project.check()).exitCode).toBe(1);
  const heard = project.read('heard.txt');
  for (const name of ['run', 'found', 'began', 'step_began', 'step_ended', 'seen', 'ended', 'printed', 'finished']) {
    expect(heard).toContain(`"action":"${name}"`);
  }
  expect(heard).toContain('Ada');
  expect(heard).not.toContain('sesame');
});

/** A report that writes down all it hears, and answers `last` at the end. */
const HEARS = (last = '{}') => `import { appendFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
const actions = ['found', 'began', 'step_began', 'step_ended', 'seen', 'printed', 'ended', 'finished'];
for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, action, params } = JSON.parse(line);
  if (method === 'shutdown') break;
  if (method === 'call') appendFileSync('heard.jsonl', JSON.stringify({ action, ...params }) + '\\n');
  const hello = { name: 'ours', version: '1.0.0', protocol: 1, kinds: ['report'], options: [], actions: actions.map(name => ({ name, description: name })) };
  const result = method === 'hello' ? hello : method === 'open' ? id : action === 'finished' ? ${last} : null;
  process.stdout.write(JSON.stringify({ id, result }) + '\\n');
}
`;
const heard = (project: Project) => project.read('heard.jsonl').trim().split('\n').map(line => JSON.parse(line));

for (const runtime of ['native', 'node']) {
  test(`a report hears all that our own page shows, of tests in ${runtime}`, async ({ project }) => {
    if (runtime === 'node') project.env.EVERYTEST_RUNTIME = 'node';
    project.env.SHOP_PASSWORD = 'correct-horse';
    project.write({
      'tools/ours.mjs': HEARS(),
      'everytest.config.ts': `export default { reporter: ['json', { plugin: '${REPORT}' }] };\n`,
      'a.spec.ts': `import { expect, test } from 'everytest';
test('good', { annotation: { type: 'issue', description: 'shop-7' } }, async ({}, info) => {
  console.log('from good');
  await info.attach('notes', { body: 'by hand, correct-horse', contentType: 'text/plain' });
  await test.step('outside', async () => { await test.step('inside', () => {}); });
});
test('bad', () => { expect(1).toBe(2); });
`,
    });
    lock(project);
    expect((await project.check()).exitCode).toBe(1);
    const events = heard(project);
    const of = (action: string) => events.filter(event => event.action === action);
    const [good, bad] = of('found')[0].tests.map((test: { id: string }) => test.id);
    const steps = of('step_began').filter(({ test }) => test === good);
    const outside = steps.find(({ title }) => title === 'outside');
    expect(steps.find(({ title }) => title === 'inside').parent).toBe(outside.step);
    expect(of('step_ended').filter(({ test }) => test === good)).toHaveLength(steps.length);
    expect(of('printed').find(({ text }) => text.includes('from good')).test).toBe(good);
    const ended = (id: string) => of('ended').find(({ test }) => test === id);
    if (runtime === 'native') {
      expect(ended(good).annotations).toEqual([{ type: 'issue', description: 'shop-7' }]);
      expect(ended(good).attachments).toMatchObject([{ name: 'notes', content_type: 'text/plain' }]);
      expect(Buffer.from(ended(good).attachments[0].body, 'base64').toString()).toBe('by hand, •••');
    }
    expect(ended(bad).errors[0].snippet).toContain('expect(1).toBe(2)');
    // What it is told last, it is told before the test is over.
    const told = events.filter(({ test }) => test === good);
    expect(told.indexOf(ended(good))).toBe(told.length - 1);
    expect(project.read('heard.jsonl')).not.toContain('correct-horse');
  });
}

test('another program can write the page in the place of ours', async ({ project }) => {
  project.write({
    'tools/ours.mjs': HEARS("{ lines: ['The report: theirs'] }").replace('options: []', "options: [{ name: 'outputFolder' }]"),
    'everytest.config.ts': `export default { reporter: [['html', { outputFolder: 'x' }]], plugins: { html: '${REPORT}' } };\n`,
    'a.spec.ts': TESTS,
  });
  const unasked = await project.check();
  expect(unasked.said).toContain(`names a program of its own:\n\n    ${REPORT}`);
  expect(project.has('heard.jsonl')).toBe(false);
  lock(project);
  const { said, exitCode } = await project.check();
  expect(said).toContain('stands in for the plugin html');
  expect(said).toContain('The report: theirs');
  expect(said).toContain('1 failed, 1 passed');
  expect(exitCode).toBe(1);
  expect(heard(project).at(-1).action).toBe('finished');
  expect(project.has('x/index.html')).toBe(false);
});
