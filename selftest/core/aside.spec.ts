import { test, expect, type Project } from '../project';

const SHOP = `import { test, expect } from 'everytest';
test('adds a mug', () => {});
test.describe('signed in', () => {
  test('keeps the session', () => { throw new Error('no greeting'); });
});
`;
const KEEPS = 'tests/shop.spec.ts › signed in › keeps the session';
const day = (from: number) => new Date(Date.now() + from * 86_400_000).toISOString().slice(0, 10);

function shop(project: Project, line: object, config = '') {
  project.write({
    'tests/shop.spec.ts': SHOP,
    'everytest.config.ts': `export default { ${config} };`,
    'everytest.aside.json': JSON.stringify([{ test: KEEPS, why: 'The greeting comes late', until: day(7), ...line }]),
  });
}

test('a test set aside fails, is reported, and does not fail the run', async ({ project }) => {
  shop(project, {});
  const { stdout, exitCode } = await project.check('-j1');
  expect(stdout).toContain(`Set aside until ${day(7)}: The greeting comes late`);
  expect(stdout).toContain('no greeting');
  expect(stdout).toContain('1 failed but set aside, 1 passed');
  expect(exitCode).toBe(0);
  const { totals, tests } = project.lastRun();
  expect(totals).toMatchObject({ failed: 0, set_aside: 1, passed: 1 });
  expect(tests.map(({ verdict }) => verdict)).toEqual(['passed', 'set_aside']);
});

test('it counts again after its last day', async ({ project }) => {
  shop(project, { until: day(-1) });
  const { stdout, exitCode } = await project.check('-j1');
  expect(stdout).toContain(`Was set aside until ${day(-1)}: The greeting comes late`);
  expect(stdout).toContain('1 failed, 1 passed');
  expect(exitCode).toBe(1);
});

test('its last day is part of it', async ({ project }) => {
  shop(project, { until: day(0) });
  expect((await project.check('-j1')).exitCode).toBe(0);
});

test('only in the project it names', async ({ project }) => {
  shop(project, { project: 'one' }, `projects: [{ name: 'one' }, { name: 'two' }]`);
  const { stdout, exitCode } = await project.check('-j1');
  expect(stdout).toContain('1 failed, 1 failed but set aside, 2 passed');
  expect(exitCode).toBe(1);
});

test('what is said about a project counts there, wherever it stands', async ({ project }) => {
  shop(project, {}, `projects: [{ name: 'one' }, { name: 'two' }]`);
  const line = { test: KEEPS, why: 'The greeting comes late' };
  project.write({ 'everytest.aside.json': JSON.stringify([{ ...line, until: day(7) }, { ...line, project: 'two', until: day(-1) }]) });
  const { stdout, exitCode } = await project.check('-j1');
  expect(stdout).toContain('1 failed, 1 failed but set aside, 2 passed');
  expect(stdout).toContain(`Was set aside until ${day(-1)}`);
  expect(exitCode).toBe(1);
});

test('a test beside the project is named by the way there', async ({ project }) => {
  const line = { test: KEEPS.replace('tests/', '../tests/'), why: 'The greeting comes late', until: day(7) };
  project.write({
    'tests/shop.spec.ts': SHOP,
    'app/everytest.config.ts': `export default { testDir: '../tests' };`,
    'app/everytest.aside.json': JSON.stringify([line]),
  });
  const { stdout, exitCode } = await project.check('-j1', '--config=app/everytest.config.ts');
  expect(stdout).toContain('1 failed but set aside, 1 passed');
  expect(exitCode).toBe(0);
});

test('another failure still fails the run, and only that one counts for --max-failures', async ({ project }) => {
  shop(project, {});
  project.write({ 'tests/z.spec.ts': `import { test } from 'everytest';\ntest('breaks', () => { throw new Error('broken'); });\n` });
  const { stdout, exitCode } = await project.check('-j1', '--max-failures=1');
  expect(stdout).toContain('1 failed, 1 failed but set aside, 1 passed');
  expect(exitCode).toBe(1);
});

test('one that passes on a second try is no flaky test for --fail-on-flaky-tests', async ({ project }) => {
  shop(project, {});
  project.write({ 'tests/shop.spec.ts': SHOP.replace("() => { throw new Error('no greeting'); }", '({}, info) => expect(info.retry).toBe(1)') });
  const given = ['-j1', '--retries=1', '--fail-on-flaky-tests'];
  const { stdout, exitCode } = await project.check(...given);
  expect(stdout).toContain('1 flaky, 1 passed');
  expect(exitCode).toBe(0);
  project.write({ 'everytest.aside.json': '[]' });
  expect((await project.check(...given)).exitCode).toBe(1);
});

test('reports for other programs say so', async ({ project }) => {
  shop(project, {}, `reporter: [['github'], ['json', { outputFile: 'all.json' }], ['junit', { outputFile: 'all.xml' }]]`);
  const { stdout } = await project.check('-j1');
  expect(stdout).toContain('::warning file=');
  expect(stdout).not.toContain('::error');
  const all = JSON.parse(project.read('all.json'));
  expect(all.stats).toMatchObject({ expected: 2, unexpected: 0 });
  const [spec] = all.suites[0].suites[0].specs;
  expect(spec).toMatchObject({ ok: true, tests: [{ status: 'expected', expectedStatus: 'failed', results: [{ status: 'failed' }] }] });
  expect(spec.tests[0].annotations).toEqual([{ type: 'set aside', description: `until ${day(7)}: The greeting comes late` }]);
  const xml = project.read('all.xml');
  expect(xml).toContain('tests="2" failures="0" skipped="1" errors="0"');
  expect(xml).toContain(`<skipped message="Set aside until ${day(7)}: The greeting comes late">`);
  expect(xml).toContain('no greeting');
});

test('one that never passed is no flaky test for JUnit', async ({ project }) => {
  shop(project, {}, `reporter: [['junit', { outputFile: 'all.xml', includeRetries: true }]]`);
  expect((await project.check('-j1', '--retries=2')).exitCode).toBe(0);
  const xml = project.read('all.xml');
  expect(xml).not.toContain('<flaky');
  expect(xml.match(/<rerun/g)).toHaveLength(2);
  expect(xml).toContain('tests="2" failures="0" skipped="1" errors="0"');
});

test('a line without a reason stops the run', async ({ project }) => {
  shop(project, { why: '' });
  const { stderr, exitCode } = await project.check('-j1');
  expect(stderr).toContain(`everytest.aside.json does not say why "${KEEPS}" is set aside`);
  expect(exitCode).toBe(1);
});

test('its failure keeps passwords out of the reports', async ({ project }) => {
  const given = ['kept', 'quiet', '4711'].join('-');
  shop(project, {}, `reporter: [['list'], ['junit', { outputFile: 'all.xml' }]]`);
  project.write({ 'tests/shop.spec.ts': SHOP.replace("'no greeting'", '`no greeting for ${process.env.SHOP_PASSWORD}`') });
  project.env.SHOP_PASSWORD = given;
  const { said, exitCode } = await project.check('-j1');
  expect(exitCode).toBe(0);
  for (const text of [said, project.read('all.xml')]) {
    expect(text).toContain('no greeting for');
    expect(text).not.toContain(given);
  }
});
