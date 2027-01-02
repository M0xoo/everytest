// Test files in a format that only a plugin knows.
import { createHash } from 'node:crypto';
import { normalize } from 'node:path';
import { readFileSync } from 'node:fs';
import { everytest, expect, Project, test } from '../project';

const CASES = './tools/cases.mjs';

async function set(project: Project, sums: string, edits: [string, string][] = []) {
  await project.run([everytest, 'plugin', 'new', 'format', 'tools/cases.mjs']);
  for (const [from, to] of edits) project.edit('tools/cases.mjs', from, to);
  project.write({
    'tests/sums.cases': sums,
    'tests/usual.spec.ts': "import { test } from 'everytest';\ntest('usual', () => {});\n",
    'everytest.config.ts': `export default { formats: ['${CASES}'], testDir: 'tests' };\n`,
  });
  const sha256 = createHash('sha256').update(readFileSync(project.at('tools/cases.mjs'))).digest('hex');
  project.write({ 'everytest.lock': JSON.stringify({ programs: { [CASES]: { sha256 } } }) });
  project.env.CI = '1';
}

test('a new format passes its checks', async ({ project }) => {
  await set(project, '1 + 1 = 2\n');
  const checked = await project.run([everytest, 'plugin', 'check', CASES, '--', 'tests/sums.cases']);
  expect(checked.stdout).not.toContain('✗');
  expect(checked.stdout.match(/✓/g)).toHaveLength(6);
  expect(checked.exitCode).toBe(0);
});

test('its files run beside the usual ones, and fail at their own lines', async ({ project }) => {
  await set(project, '# Sums\n1 + 1 = 2\n\n2 + 3 = 6\n');
  const { said, exitCode } = await project.check();
  expect(said).toContain(normalize('✓ tests/sums.cases:2 › 1 + 1 = 2'));
  expect(said).toContain(normalize('✗ tests/sums.cases:4 › 2 + 3 = 6'));
  expect(said).toMatch(/>\s+4 \| 2 \+ 3 = 6/);
  expect(said).toContain('1 failed, 2 passed');
  expect(exitCode).toBe(1);
  expect((await project.check('sums.cases:2')).said).toContain('1 passed');
  // The next run reads it again.
  project.edit('tests/sums.cases', '= 6', '= 5');
  expect((await project.check()).said).toContain('3 passed');
});

test('what is wrong with a file is said before anything runs', async ({ project }) => {
  await set(project, '1 + 1 = 2\nnonsense\n');
  const { said, exitCode } = await project.check();
  expect(said).toMatch(/tests[\\/]sums\.cases:2:1: expected something like 2 \+ 3 = 5, and found nonsense/);
  expect(said).not.toContain('passed');
  expect(exitCode).toBe(1);
});

for (const [what, sums, edit, reason] of [
  ['has no test', '# Nothing\n', ['', ''], /it claims .*sums\.cases, and finds no test in it/],
  ['has fewer tests than it said', '1 + 1 = 2\n', ['tests += 1;', 'tests += 2;'], /says that there are 2 tests in it, and wrote 1/],
  ['was never offered', '1 + 1 = 2\n', ['files: files.filter(isOurs)', "files: ['/else/where.cases']"], /it claims \/else\/where\.cases, which nobody offered/],
  ['makes the plugin end early', '1 + 1 = 2\n', ['translate: ({ source }) => written(source)', 'translate: () => process.exit(0)'], /`translate` failed: .*stopped/],
] as const) {
  test(`a claimed file that ${what} fails the run`, async ({ project }) => {
    await set(project, sums, edit[0] ? [[edit[0], edit[1]]] : []);
    const { said, exitCode } = await project.check();
    expect(said).toMatch(reason);
    expect(exitCode).toBe(1);
  });
}

test('its code imports modules of the plugin and other files of the format', async ({ project }) => {
  await set(project, '1 + 1 = 2\n', [
    ["import { expect, test } from 'everytest';", "import { expect, test } from 'everytest'; import { said } from 'format:words'; console.log(said);"],
    ["{ name: 'translate', kind", "{ name: 'modules', kind: 'read', description: 'What they share' },\n      { name: 'translate', kind"],
    ['  translate: (', "  modules: () => ({ words: \"export const said = 'from a module';\" }),\n  translate: ("],
  ]);
  const { said } = await project.check();
  expect(said).toContain('from a module');
  expect(said).toContain('2 passed');
});

test('a test of it carries on where it stopped', async ({ project }) => {
  await set(project, '1 + 1 = 3\n', [
    ['test(${JSON.stringify(text.trim())}, () => {', "test('a sum', async ({ page }) => {"],
    ['  expect((${first}) ${sign} (${second})).toBe(${result});', "  await page.setContent('<p>1'); expect(await page.evaluate(() => (${first}) ${sign} (${second}))).toBe(${result});"],
  ]);
  project.agree(CASES);
  try {
    const { said } = await project.checkAgain('sums.cases', '--continue', 'always');
    expect(said).toContain(normalize('tests/sums.cases:1 › a sum'));
    expect(said).toContain('Received: 2');
    project.edit('tests/sums.cases', '= 3', '= 2');
    const again = await project.checkAgain('sums.cases', '--continue', 'always');
    expect(again.said).toContain('Carried on from where the test stopped');
    expect(again.said).toContain('It passes from there on.');
    expect(again.exitCode).toBe(0);
  } finally {
    await project.stop();
  }
});
