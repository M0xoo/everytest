// Test files whose plugin runs the tests itself, as the program of another test tool does.
import { createHash } from 'node:crypto';
import { normalize } from 'node:path';
import { everytest, expect, freePort, Project, test } from '../project';

const TOOL = './tools/sums.mjs';

/** Runs lines such as `1 + 1 = 2`; `=?` is a flaky one, and `skip` before it leaves it out. */
const PROGRAM = `import { createInterface } from 'node:readline';
const send = message => process.stdout.write(JSON.stringify(message) + '\\n');
const sums = source => source.split('\\n').flatMap((text, at) => text.trim() ? [{ text, line: at + 1 }] : []);
let of;
let sources = {};
const say = (event, data) => send({ session: of, event, data });
async function run({ file, tests }) {
  const { readFileSync } = await import('node:fs');
  const all = sums(readFileSync(file, 'utf8'));
  for (const { index, attempt } of tests) {
    const { text, line } = all[index];
    say('began', { index });
    say('printed', { text: 'counting ' + text + '\\n' });
    const [, first, second, sign, result] = /(\\d+) \\+ (\\d+) (=\\??) (\\d+)/.exec(text);
    const is_right = +first + +second === +result && (sign === '=' || attempt > 0);
    const errors = is_right ? [] : [{ message: 'that is ' + (+first + +second), file, line, column: 1 }];
    const status = text.startsWith('skip') ? 'skipped' : is_right ? 'passed' : 'failed';
    say('ended', { index, status, duration: 1, errors: status === 'skipped' ? [] : errors, steps: [{ title: 'add', start: 0, duration: 1 }] });
    if (status === 'failed') return;
  }
}
const actions = {
  claims: ({ files }) => ({ files: files.filter(file => file.endsWith('.sums')) }),
  collect: ({ source }) => ({ tests: sums(source).map(({ text, line }) => ({ title: text, suites: ['sums'], line })) }),
  run,
};
for await (const text of createInterface({ input: process.stdin })) {
  const { id, method, action, params } = JSON.parse(text);
  if (method === 'shutdown') break;
  let result = null;
  if (method === 'hello') result = { name: 'sums', version: '1.0.0', protocol: 1, kinds: ['format'], options: [], actions: Object.keys(actions).map(name => ({ name, kind: 'read', description: name })) };
  if (method === 'open') result = of = id;
  if (method === 'call' && !Object.hasOwn(actions, action)) {
    send({ id, error: { code: 'unsupported', message: 'unsupported action ' + action } });
    continue;
  }
  if (method === 'call') result = (await actions[action](params)) ?? null;
  send({ id, result });
}
`;

function set(project: Project, sums: string, ...edits: [string, string][]) {
  let program = PROGRAM;
  for (const [from, to] of edits) {
    expect(program).toContain(from);
    program = program.replace(from, () => to);
  }
  project.write({
    'tools/sums.mjs': program,
    'tests/all.sums': sums,
    'tests/usual.spec.ts': "import { test } from 'everytest';\ntest('usual', () => {});\n",
    'everytest.config.ts': `export default { formats: ['${TOOL}'], testDir: 'tests', timeout: 2000 };\n`,
    'everytest.lock': JSON.stringify({ programs: { [TOOL]: { sha256: createHash('sha256').update(program).digest('hex') } } }),
  });
  project.env.CI = '1';
}

test('its tests run beside the usual ones, and the plugin passes its checks', async ({ project }) => {
  set(project, '1 + 1 = 2\n2 + 2 = 5\nskip 1 + 1 = 3\n3 + 3 = 6\n');
  const { said, exitCode } = await project.check();
  expect(said).toContain(normalize('✓ tests/all.sums:1 › sums › 1 + 1 = 2'));
  expect(said).toContain(normalize('✗ tests/all.sums:2 › sums › 2 + 2 = 5'));
  expect(said).toContain('that is 4');
  expect(said).toMatch(/>\s+2 \| 2 \+ 2 = 5/);
  expect(said).toContain('counting 3 + 3 = 6');
  expect(said).toMatch(/1 failed, 1 skipped, 3 passed|1 failed, 3 passed, 1 skipped/);
  expect(exitCode).toBe(1);
  const checked = await project.run([everytest, 'plugin', 'check', TOOL, '--', 'tests/all.sums']);
  expect(checked.stdout).not.toContain('✗');
  expect(checked.stdout).toContain('✓ runs them all');
  expect(checked.exitCode).toBe(0);
});

test('EveryTest picks them by line and title, and tries them again', async ({ project }) => {
  set(project, '1 + 1 = 2\n2 + 2 =? 4\n3 + 3 = 6\n');
  expect((await project.check('all.sums:3')).said).toContain('1 passed');
  expect((await project.check('--grep', '3 \\+ 3')).said).toContain('1 passed');
  const { said, exitCode } = await project.check('--retries=1');
  expect(said).toMatch(/1 flaky/);
  expect(exitCode).toBe(0);
  expect((await project.check()).exitCode).toBe(1);
});

for (const [what, edit, reason] of [
  ['says that a test with an error passed', ["{ index, status, duration: 1, errors: status === 'skipped' ? [] : errors", "{ index, status: 'passed', duration: 1, errors: [{ message: 'but no' }]"], 'but no'],
  ['does not say how a test ended', ["say('ended', {", "void ({"], 'did not say how this test ended'],
  ['answers with an error', ["if (method === 'call') result =", "if (action === 'run') { send({ id, error: { code: 'internal', message: 'no luck today' } }); continue; }\n  if (method === 'call') result ="], 'no luck today'],
  ['ends early', ["say('began', { index });", "say('began', { index }); process.exit(0);"], 'worker'],
  ['hangs', ["say('began', { index });", "say('began', { index }); await new Promise(done => setTimeout(done, 1e9));"], 'did not stop it'],
  ['makes up a status', ["{ index, status, duration", "{ index, status: 'splendid', duration"], '"splendid"'],
] as [string, [string, string], string][]) {
  test(`a plugin that ${what} fails the test`, async ({ project }) => {
    set(project, '1 + 1 = 2\n', edit);
    const { said, exitCode } = await project.check();
    expect(said).toContain(normalize('✗ tests/all.sums:1 › sums › 1 + 1 = 2'));
    expect(said).toContain(reason);
    expect(said).toContain('1 failed, 1 passed');
    expect(exitCode).toBe(1);
  });
}

test('it prepares once for all its workers, and cleans up', async ({ project }) => {
  set(project, '1 + 1 = 3\n2 + 2 = 5\n', ['  run,', "  run,\n  setup: ({ files }) => (console.error('set up', files.length), { env: { ROOM: 'seven' } }),\n  teardown: () => void console.error('torn down'),"],
    ["say('printed', { text: 'counting '", "say('printed', { text: 'in room ' + env.ROOM + ', counting '"],
    ["result = of = id;", "result = of = id, env = params.env;"], ['let of;', 'let of, env;']);
  const { said } = await project.check();
  expect(said).toContain('in room seven, counting 1 + 1 = 3');
  expect(said).toContain('in room seven, counting 2 + 2 = 5');
  expect(said.match(/set up 1$/gm)).toHaveLength(1);
  expect(said.match(/torn down/g)).toHaveLength(1);
});

test.describe('a file that goes on after a failure', () => {
  const GOES_ON: [string, string][] = [
    ["collect: ({ source }) => ({ tests:", 'collect: ({ source }) => ({ goes_on: true, tests:'],
    ["    if (status === 'failed') return;", "    if (status === 'failed' && retries > 0) tests.splice(tests.indexOf(turn) + 1, 0, { index, attempt: attempt + 1, retries: retries - 1 });"],
    ['for (const { index, attempt } of tests) {', 'console.error(`pid ${process.pid}`);\n  for (const turn of tests) {\n    const { index, attempt, retries } = turn;'],
  ];
  const workers = (said: string) => new Set(said.match(/pid \d+/g)).size;

  test('stays in its worker, and tries again there', async ({ project }) => {
    set(project, '1 + 1 = 3\n2 + 2 =? 4\n3 + 3 = 6\n4 + 4 = 9\n', ...GOES_ON);
    const { said, exitCode } = await project.check('all.sums', '--retries=2');
    expect(said).toMatch(/2 failed, 1 flaky, 1 passed/);
    expect(said.match(/✗ .*1 \+ 1 = 3.* \d+ms/g)).toHaveLength(3);
    expect(workers(said)).toBe(1);
    expect(exitCode).toBe(1);
    const checked = await project.run([everytest, 'plugin', 'check', TOOL, '--', 'tests/all.sums']);
    expect(checked.stdout).not.toContain('✗');
  });

  test('counts every failure for --max-failures', async ({ project }) => {
    set(project, '1 + 1 = 3\n2 + 2 = 5\n', ...GOES_ON);
    project.write({ 'tests/more.sums': '3 + 3 = 6\n' });
    expect((await project.check('sums', '-j1', '--max-failures=2')).said).toMatch(/2 failed, 1 did not run/);
  });

  test('does not count one that is set aside', async ({ project }) => {
    set(project, '1 + 1 = 3\n2 + 2 = 5\n', ...GOES_ON);
    project.write({
      'tests/more.sums': '3 + 3 = 6\n',
      'everytest.aside.json': JSON.stringify([{ test: 'tests/all.sums › sums › 1 + 1 = 3', why: 'The sum is wrong', until: '2999-01-01' }]),
    });
    expect((await project.check('sums', '-j1', '--max-failures=2')).said).toMatch(/1 failed, 1 failed but set aside, 1 passed/);
  });

  test('runs the rest in a new worker when its program ends', async ({ project }) => {
    set(project, '1 + 1 = 3\n2 + 2 = 4\n3 + 3 = 6\n', ...GOES_ON, ["say('began', { index });", "say('began', { index }); if (index === 1) process.exit(0);"]);
    const { said } = await project.check('all.sums');
    expect(said).toMatch(/2 failed, 1 passed/);
    expect(workers(said)).toBe(2);
  });

  test('has failed where the plugin does not try again', async ({ project }) => {
    set(project, '1 + 1 = 3\n', ...GOES_ON, ['&& retries > 0)', '&& false)']);
    const { said, exitCode } = await project.check('all.sums', '--retries=1');
    expect(said).toContain('did not say how this test ended');
    expect(exitCode).toBe(1);
  });
});

test('what it says is secret is hidden', async ({ project }) => {
  set(project, '1 + 1 = 2\n', ["say('printed', {", "say('secret', 'counting 1');\n    say('printed', {"]);
  const { said, exitCode } = await project.check();
  expect(said).not.toContain('counting 1');
  expect(said).toContain(' + 1 = 2');
  expect(exitCode).toBe(0);
});

test('it uses the browser that all other tests use', async ({ project }) => {
  set(project, '1 + 1 = 2\n', [
    'async function run({ file, tests }) {',
    `const asked = new Map();
let last = 0;
const use = (method, session, action, params) => new Promise(done => {
  asked.set(++last, done);
  say('use', { id: last, plugin: 'chromium', method, session, action, params });
});
async function run({ file, tests }) {
  const opened = await use('open', undefined, undefined, {});
  say('printed', { text: 'opened ' + (typeof opened.result) + '\\n' });
  await use('close', opened.result);`,
  ], ['  run,', '  run,\n  used: ({ id, ...answer }) => asked.get(id)(answer),'],
  // Answers have to be read while a run goes on.
  ['if (method === \'call\') result = (await actions[action](params)) ?? null;\n  send({ id, result });', "if (method === 'call') Promise.resolve(actions[action](params)).then(result => send({ id, result: result ?? null }));\n  else send({ id, result });"]);
  const { said, exitCode } = await project.check();
  expect(said).toContain('opened number');
  expect(exitCode).toBe(0);
});

test('it carries on with a test that waits where it stopped', async ({ project }) => {
  set(project, '1 + 1 = 3\n', ['let of;', 'let of, stopped;'], ['async function run({ file, tests }) {', 'async function run({ file, tests, keep }) {\n  stopped = file;'],
    ['steps: [', 'kept: keep, steps: ['],
    ['  run,', `  run,
  async carry_on() {
    const { readFileSync } = await import('node:fs');
    const is_right = readFileSync(stopped, 'utf8').includes('= 2');
    const errors = is_right ? [] : [{ message: 'still wrong' }];
    return { result: { index: 0, status: is_right ? 'passed' : 'failed', errors, kept: true } };
  },`]);
  project.agree(TOOL);
  try {
    expect((await project.checkAgain('all.sums', '--continue', 'always')).said).toContain('that is 2');
    const waits = await project.checkAgain('all.sums', '--continue', 'always');
    expect(waits.said).toContain('Carried on from where the test stopped:');
    expect(waits.said).toContain('still wrong');
    project.edit('tests/all.sums', '= 3', '= 2');
    const { said, exitCode } = await project.checkAgain('all.sums', '--continue', 'always');
    expect(said).toContain('It passes from there on.');
    expect(exitCode).toBe(0);
  } finally {
    await project.stop();
  }
});

test('the server of the app is started again when a kept test is stuck', async ({ project }) => {
  const port = await freePort();
  const ask = `(await (await fetch('http://127.0.0.1:${port}')).text()).trim()`;
  set(project, '1 + 1 = 2\n',
    ['const is_right = ', `const app = ${ask};\n    const is_right = app === 'right' && `],
    ["' + (+first + +second)", "' + app"],
    ['that is ', 'the app is '],
    ['steps: [', 'kept: true, steps: ['],
    ['  run,', `  run,
  async carry_on() {
    if (${ask} !== 'right') return { problem: 'the app is still wrong', stuck: true };
    return { result: { index: 0, status: 'passed' } };
  },`]);
  project.write({
    'app/word.txt': 'wrong',
    'app/server.mjs': `import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
const word = readFileSync('word.txt', 'utf8');
createServer((_, response) => response.end(word)).listen(${port}, '127.0.0.1');
`,
    'everytest.config.ts': `export default {
  formats: ['${TOOL}'], testDir: 'tests', timeout: 2000,
  webServer: { command: 'node server.mjs', cwd: 'app', url: 'http://127.0.0.1:${port}' },
};
`,
  });
  project.agree(TOOL);
  try {
    expect((await project.checkAgain('all.sums', '--continue', 'always')).said).toContain('the app is wrong');
    project.edit('app/word.txt', 'wrong', 'right');
    const { said, exitCode } = await project.checkAgain('all.sums', '--continue', 'always');
    expect(said).toMatch(/`node server\.mjs` is restarted[^]*Carried on from where the test stopped:/);
    expect(said).toContain('It passes from there on.');
    expect(exitCode).toBe(0);
  } finally {
    await project.stop();
  }
});

test('a kept test that goes on failing after the app has changed starts over', async ({ project }) => {
  set(project, '1 + 1 = 3\n', ['steps: [', 'kept: keep, steps: ['], ['async function run({ file, tests }) {', 'async function run({ file, tests, keep }) {'],
    ['  run,', `  run,
  carry_on: () => ({ result: { index: 0, status: 'failed', errors: [{ message: 'still wrong' }], kept: true } }),`]);
  const port = await freePort();
  project.write({
    'app/word.txt': 'wrong',
    'app/server.mjs': `import { createServer } from 'node:http';
createServer((_, response) => response.end('up')).listen(${port}, '127.0.0.1');
`,
    'everytest.config.ts': `export default {
  formats: ['${TOOL}'], testDir: 'tests', timeout: 2000,
  webServer: { command: 'node server.mjs', cwd: 'app', url: 'http://127.0.0.1:${port}' },
};
`,
  });
  project.agree(TOOL);
  try {
    expect((await project.checkAgain('all.sums', '--continue', 'always')).said).toContain('that is 2');
    project.edit('app/word.txt', 'wrong', 'right');
    const { said, exitCode } = await project.checkAgain('all.sums', '--continue', 'always');
    expect(said).toContain('Starting over: it failed further on, and the app has changed too.');
    expect(said).toContain('that is 2');
    expect(exitCode).toBe(1);
  } finally {
    await project.stop();
  }
});
