// What the command line answers when it cannot run any test, and what it prints besides results.
import { everytest, expect, test } from '../project';

const ONE = `import { test } from 'everytest';\ntest('one', () => {});\n`;

test.beforeEach(({ project }) => project.write({ 'a.spec.ts': ONE }));

for (const [given, exitCode, message] of [
  ['--nope', 2, "unexpected argument '--nope' found"],
  ['--shard=3/2', 2, "invalid value '3/2' for '--shard <PART/ALL>': it has to be like `2/5`"],
  ['--isolate maybe', 2, "invalid value 'maybe' for '--isolate <true|false>'"],
  ['--continue sometimes', 2, "invalid value 'sometimes' for '--continue <WHEN>'"],
  ['-u some', 2, "invalid value 'some' for '--update-snapshots [<WHICH>]'"],
  ['-x --max-failures=2', 2, "the argument '-x' cannot be used with '--max-failures <MAX_FAILURES>'"],
  ['--workers=zero', 1, 'Error: "zero" is not a number of workers'],
  ['--config none.ts', 1, 'none.ts does not exist'],
  ['--project=web', 1, 'Error: there is no project "web", as none has a name\n'],
  ['nowhere', 1, 'Error: no tests found'],
  ['-g (', 1, '--grep "(" is not a regular expression: Unbalanced parenthesis'],
  ['--grep-invert [', 1, '--grep-invert "[" is not a regular expression: '],
] as const) {
  test(`everytest check ${given}`, async ({ project }) => {
    const ran = await project.check(...given.split(' '));
    expect(ran.stderr).toContain(message);
    expect(ran.stdout).toBe('');
    expect(ran.exitCode).toBe(exitCode);
  });
}

test('Node names the option that is wrong too', async ({ project }) => {
  project.env.EVERYTEST_RUNTIME = 'node';
  const { stderr, exitCode } = await project.check('-g', '(');
  expect(stderr).toContain('--grep "(" is not a regular expression: Unterminated group');
  expect(exitCode).toBe(1);
});

test('a project that is not there, and those that are', async ({ project }) => {
  project.write({ 'everytest.config.ts': `export default { projects: [{}, { name: 'phone' }, { name: 'tablet' }] };` });
  const { stderr } = await project.check('--project=web');
  expect(stderr).toBe('  Error: there is no project "web"; there is "phone", "tablet"\n');
});

test('an option from everywhere is explained', async ({ project }) => {
  const { stdout, exitCode } = await project.run([everytest, 'check', '--help']);
  const options = stdout.match(/^ +(-\w, )?--[\w-]+/gm)!.map((option) => option.trim().split(' ').at(-1));
  for (const option of ['--grep', '--project', '--shard', '--workers', '--retries', '--isolate', '--continue', '--reporter', '--last-failed']) {
    expect(options).toContain(option);
  }
  expect(exitCode).toBe(0);
});

test('its version, and what it can do', async ({ project }) => {
  expect((await project.run([everytest, '--version'])).stdout).toMatch(/^everytest \d+\.\d+\.\d+\n$/);
  const nothing = await project.run([everytest]);
  expect(nothing.stderr).toMatch(/check[^]*mcp[^]*stop/);
  expect(nothing.exitCode).toBe(2);
});

test('--list names the tests and runs none', async ({ project }) => {
  project.write({ 'b.spec.ts': `import { test } from 'everytest';\ntest.describe('group', () => {\n  test('two', () => { throw new Error('it ran'); });\n});\n` });
  const { stdout, exitCode } = await project.check('--list');
  expect(stdout).toBe('  a.spec.ts:2 › one\n  b.spec.ts:3 › group › two\n  2 tests\n');
  expect(exitCode).toBe(0);
});

test.describe('a test file that cannot be read', () => {
  test('has a mistake in it', async ({ project }) => {
    project.write({ 'b.spec.ts': `import { test } from 'everytest';\ntest('two', () => { const = 1 });\n` });
    const { stderr, exitCode } = await project.check();
    expect(stderr).toMatch(/Error: some test files could not be loaded\n\n  ✗ b\.spec\.ts could not be loaded\n\n    SyntaxError: [^]*at b\.spec\.ts:2:27\n/);
    expect(exitCode).toBe(1);
  });

  for (const [what, line] of [
    ['a file for its names', "import { word } from './gone'; test('two', () => { console.log(word); });"],
    ['a file for what it does', "import './gone';"],
    ['a package for what it does', "import 'gone';"],
  ]) {
    test(`imports ${what}, which is not there`, async ({ project }) => {
      project.write({ 'b.spec.ts': `import { test } from 'everytest';\n${line}\ntest('three', () => {});\n` });
      const { said, exitCode } = await project.check();
      expect(said).toMatch(/Cannot find (module|package) '(.\/)?gone'/);
      expect(exitCode).toBe(1);
    });
  }
});

test('a file that is imported for what it does does it', async ({ project }) => {
  project.write({ 'setup.ts': "console.log('set up');", 'a.spec.ts': `import './setup';\n${ONE}` });
  const { stdout, exitCode } = await project.check();
  expect(stdout).toContain('set up\n');
  expect(exitCode).toBe(0);
});

test('test.only runs alone, unless it is forbidden', async ({ project }) => {
  project.write({ 'a.spec.ts': `${ONE}test.only('two', () => {});\n` });
  expect((await project.check()).stdout).toMatch(/✓ a\.spec\.ts:3 › two [^]*\n  1 passed/);
  const forbidden = await project.check('--forbid-only');
  expect(forbidden.stderr).toContain('Error: test.only is forbidden, and a test uses it');
  expect(forbidden.exitCode).toBe(1);
});

test('a title is found from its start and to its end', async ({ project }) => {
  for (const [grep, found] of [['one$', '1 tests'], ['spec\\.ts one', '1 tests'], ['^one', 'no tests found']]) {
    expect((await project.check('--list', '-g', grep)).said).toContain(found);
  }
});

test('says that Node is gone instead of waiting for it', async ({ project }) => {
  project.write({
    'node_modules/ends/index.js': 'exports.end = () => process.exit(0);\nexports.one = () => 1;\n',
    'a.spec.ts': `import { test } from 'everytest';\nimport { end } from 'ends';\nend();\ntest('one', () => {});\n`,
    'b.spec.ts': `import { test } from 'everytest';\nimport { one } from 'ends';\ntest(String(one()), () => {});\n`,
  });
  const { exitCode, stderr } = await project.check('--workers=1');
  expect(exitCode).toBe(1);
  expect(stderr).toContain('b.spec.ts could not be loaded');
});
