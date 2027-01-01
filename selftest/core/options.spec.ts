// Runs a small suite with every option of the command line: which tests run, how they end, what they see, and the exit code.
import { existsSync, mkdirSync, readdirSync, rmSync } from 'node:fs';
import { basename, delimiter, join } from 'node:path';
import { everytest, expect, Project, test } from '../project';
import { run } from './playwright';

/** What is run, one command after the other; the last one counts. */
const COMMANDS: (string | string[])[] = [
  '',
  'first',
  'FIRST',
  'f.*t\\.spec',
  'second.spec.ts:4',
  'second.spec.ts first.spec.ts:5',
  'other',
  'nowhere',
  'nowhere --pass-with-no-tests',
  '--project=other',
  '--project=OTHER',
  '--project=s*',
  '--project=nobody',
  '--project=setup',
  '--project=cleanup',
  'second --no-deps',
  '--no-deps',
  '-g @quick',
  '--grep=quick --grep-invert=two',
  '-G quick',
  'first --retries=1',
  'first -g flaky --retries=1',
  'first -g flaky --retries=1 --fail-on-flaky-tests',
  'first --timeout=1000',
  'first --timeout=0',
  'first --ignore-snapshots',
  'second --repeat-each=3',
  'first -g where --repeat-each=2 --output=elsewhere',
  'second --fully-parallel',
  'second -x',
  'first -x -j1',
  'first --max-failures=1 --workers=1',
  '--shard=1/3',
  '--shard=2/3',
  '--shard=3/3',
  '--shard=1/2 --fully-parallel',
  '--shard=2/2 --fully-parallel',
  '--shard=9/9',
  '--forbid-only',
  '--quiet second',
  'first -g while --global-timeout=60000',
  ['first', '--last-failed'],
  ['second', '--last-failed'],
  'other --last-failed',
  ['first -x -j1', 'first --last-failed'],
  ['--shard=1/2', '--shard=1/2 --last-failed'],
  ['first --last-failed-file=kept/last.json', 'second', 'first --last-failed --last-failed-file=kept/last.json'],
  '--test-list=some.txt',
  '--test-list=some.txt -g quick',
  '--test-list=nothing.txt',
  '--test-list=missing.txt',
  '--test-list-invert=some.txt',
  '--test-list=some.txt --test-list-invert=other.txt',
  '--browser=chromium second',
];

/** What chooses tests by their titles. */
const PATTERNS = [
  '--grep=QUICK',
  '--grep-invert=Quick second',
  '--grep=/quick/',
  '--grep-invert=/QUICK/ second',
  '--grep=/QUICK/gi',
  '--grep=quick/',
];

/** What is run in a suite without projects, where every test writes down that it ran. */
const IN_ORDER = [
  '-j1',
  '-j1 --shuffle=1',
  '-j1 --shuffle=2',
  '-j1 --fully-parallel --shuffle=1',
  '-j1 --fully-parallel --shuffle=monday',
  '-j1 --browser=chromium a.spec',
  '-j1 --browser=Chromium a.spec',
];

/** What is run in a suite with a tsconfig in several folders. */
const NAMED = [
  '',
  '--tsconfig=other/tsconfig.json',
  '--tsconfig=nowhere.json',
  '--config=named.config.ts',
  '--config=named.config.ts --tsconfig=tsconfig.json',
  '--config=missing.config.ts',
  '--config=number.config.ts',
  '--config=uses.config.ts',
  '--config=uses.config.ts --tsconfig=other/tsconfig.json',
];

/** How every test ended, and what the tests wrote down. */
async function outcome(project: Project, commands: string[], env = {}) {
  let ran;
  for (const command of commands) {
    rmSync(project.at('places'), { recursive: true, force: true });
    rmSync(project.at('report.json'), { force: true });
    mkdirSync(project.at('places'));
    const report = { PLACES: project.at('places'), PLAYWRIGHT_JSON_OUTPUT_NAME: project.at('report.json') };
    ran = await run(project, ['--reporter=json', ...command.split(' ').filter(Boolean)], { ...report, ...env });
  }
  const tests: string[] = [];
  const visit = (suite, titles: string[]) => {
    for (const spec of suite.specs ?? []) {
      for (const { projectName, status, results } of spec.tests) {
        const ended = { expected: 'passed', unexpected: 'failed', flaky: 'flaky', skipped: 'skipped' }[status];
        const tries = status === 'skipped' ? '' : `, ${results.length} tries`;
        tests.push(`${[projectName, ...titles, spec.title].join(' › ')}: ${ended}${tries}`);
      }
    }
    for (const inner of suite.suites ?? []) visit(inner, [...titles, inner.title]);
  };
  const suites = project.has('report.json') ? JSON.parse(project.read('report.json')).suites : [];
  for (const file of suites) visit(file, [file.title]);
  const saw = readdirSync(project.at('places')).sort().map((name) => `${name}: ${project.read(`places/${name}`)}`);
  return [`exit code ${ran.exitCode}`, ...tests.sort(), ...saw, ''].join('\n');
}

/** Capital letters are marked, as some disks take `first` and `FIRST` for the same name. */
const file = (title: string) => {
  const name = title.replace(/[A-Z]/g, '+$&').replace(/[^\w.=+-]+/g, '_');
  return ['options', `${name || 'nothing'}.txt`];
};

test.beforeEach(({ project }) => project.copy(join(__dirname, 'suites/options')));

for (const given of COMMANDS) {
  const commands = [given].flat();
  const title = commands.join(' && ');
  test(`everytest check ${title}`, async ({ project }) => {
    expect(await outcome(project, commands)).toMatchSnapshot(file(title));
  });
}

test('the time of the whole run ends in the middle of a test', async ({ project }) => {
  const command = 'first -g while --no-deps --global-timeout=';
  let ended = '';
  // On a busy machine the time can be over before the test begins.
  for (let limit = 1500; limit < 30_000 && !ended.includes('takes a while'); limit *= 2) {
    ended = await outcome(project, [`${command}${limit}`], { WHILE: '60000' });
  }
  expect(ended).toMatchSnapshot(file(`${command}1500`));
});

for (const runtime of ['native', 'node']) {
  for (const command of PATTERNS) {
    test(`patterns, in ${runtime === 'node' ? 'Node' : 'Rust'}: everytest check ${command}`, async ({ project }) => {
      expect(await outcome(project, [command], { EVERYTEST_RUNTIME: runtime })).toMatchSnapshot(file(command));
    });
  }
  for (const command of NAMED) {
    test(`names, in ${runtime === 'node' ? 'Node' : 'Rust'}: everytest check ${command}`, async ({ project }) => {
      rmSync(project.at('tests'), { recursive: true });
      project.copy(join(__dirname, 'suites/tsconfig'));
      expect(await outcome(project, [command], { EVERYTEST_RUNTIME: runtime })).toMatchSnapshot(file(`names ${command}`));
    });
  }
}

for (const command of IN_ORDER) {
  test(`in order: everytest check ${command}`, async ({ project }) => {
    rmSync(project.at('tests'), { recursive: true });
    project.copy(join(__dirname, 'suites/order'));
    expect(await outcome(project, [command])).toMatchSnapshot(file(`in-order ${command}`));
  });
}

for (const command of ['--test-list=some.txt', '--test-list-invert=some.txt second', '--browser=chromium second']) {
  test(`in Node: everytest check ${command}`, async ({ project }) => {
    expect(await outcome(project, [command], { EVERYTEST_RUNTIME: 'node' })).toMatchSnapshot(file(command));
  });
}

test('the file for the last failures is as Playwright writes it, and its variable names it too', async ({ project }) => {
  const kept = () => JSON.parse(project.read('kept/last.json'));
  await outcome(project, ['first second -g passes|fails|one'], { PLAYWRIGHT_LAST_RUN_OUTPUT_FILE: 'kept/last.json' });
  expect(JSON.stringify(kept(), null, 2) + '\n').toMatchSnapshot(file('last-failed-file'));
});

test('what decides whether the run is in color', async ({ project }) => {
  const plain = { NO_COLOR: '', FORCE_COLOR: '', DEBUG_COLORS: '', PLAYWRIGHT_FORCE_TTY: '' };
  const kinds = [
    {}, { FORCE_COLOR: '1' }, { FORCE_COLOR: '0' }, { DEBUG_COLORS: '1' }, { PLAYWRIGHT_FORCE_TTY: '1' }, { PLAYWRIGHT_FORCE_TTY: '80' },
    { PLAYWRIGHT_FORCE_TTY: 'false', FORCE_COLOR: '1' }, { PLAYWRIGHT_FORCE_TTY: '1', NO_COLOR: '1' }, { FORCE_COLOR: '1', NO_COLOR: '1' },
  ];
  const seen = [];
  for (const kind of kinds) {
    const { stdout } = await run(project, ['--reporter=list', '-g', 'fails', '--project=signed in', '--no-deps'], { ...plain, ...kind });
    expect(stdout).toContain('fails');
    seen.push(`${JSON.stringify(kind)}: ${/\x1b\[\d+m/.test(stdout) ? 'in color' : 'plain'}`);
  }
  expect(`${seen.join('\n')}\n`).toMatchSnapshot(file('colors'));
});

test('--add-reporter comes on top of the reporters of the config', async ({ project }) => {
  const files = { PLAYWRIGHT_JSON_OUTPUT_NAME: project.at('added.json'), PLAYWRIGHT_JUNIT_OUTPUT_NAME: project.at('added.xml') };
  const { exitCode, stdout } = await run(project, ['second', '--add-reporter=json,junit'], files);
  expect(exitCode).toBe(0);
  expect(stdout).toContain('begins');
  expect(JSON.parse(project.read('added.json')).stats.expected).toBe(7);
  expect(project.read('added.xml')).toContain('<testsuites');
});

test('what there is not says what there is instead', async ({ project }) => {
  test.skip(!!process.env.RECORD_WITH, 'Playwright has them');
  for (const option of ['--run-agents=all', '--update-source-method=patch']) {
    const { exitCode, stderr } = await run(project, [option], {});
    expect(exitCode, option).toBe(1);
    expect(stderr).toContain(`EveryTest does not have ${option.split('=')[0]}: `);
  }
});

test('--ui opens the project in Studio', async ({ project }) => {
  test.skip(!!process.env.RECORD_WITH, 'Playwright opens its own window');
  project.program('bin/everytest-studio', 'printf "%s\\n" "opened $1 with $EVERYTEST"; exit "${STUDIO_ENDS:-0}"');
  const PATH = `${project.at('bin')}${delimiter}${process.env.PATH}`;
  const open = (option: string, env = {}) => project.run([everytest, 'check', ...option.split(' ')], { PATH, ...env });
  const { exitCode, stdout, stderr } = await open('--ui');
  expect(exitCode, stderr).toBe(0);
  expect(stdout).toContain(basename(project.directory));
  expect(stdout).toMatch(/ with .*everytest/);
  expect(stderr).not.toContain('only --ui has an effect');
  for (const option of ['--ui second', '--ui-host=localhost', '--ui-port=0']) {
    const { stdout, stderr } = await open(option);
    expect(stdout, option).toContain('opened ');
    expect(stderr, option).toContain('only --ui has an effect');
  }
  expect((await open('--ui', { STUDIO_ENDS: '3' })).exitCode).toBe(1);
});

test('--ui without Studio says how to get it', async ({ project }) => {
  test.skip(!!process.env.RECORD_WITH, 'Playwright opens its own window');
  const HOME = project.at('home');
  const app = 'Applications/EveryTest Studio.app';
  test.skip(existsSync(`/${app}`), 'Studio is installed here');
  const { exitCode, stderr } = await run(project, ['--ui'], { PATH: project.at('nothing'), HOME });
  expect(exitCode).toBe(1);
  expect(stderr).toContain('https://everytest.dev/docs/studio/');
});

test('show-report finds the page of the last run, or of a folder', async ({ project }) => {
  test.skip(!!process.env.RECORD_WITH, 'Playwright serves its page');
  // a coding agent gets no browser
  const show = (...given: string[]) => project.run([everytest, 'show-report', ...given], { CLAUDECODE: '1' });
  expect(await show()).toMatchObject({ exitCode: 1, stderr: expect.stringContaining('No report found at') });
  await run(project, ['second', '--reporter=html'], { CLAUDECODE: '1' });
  expect(await show()).toMatchObject({ exitCode: 0, stdout: expect.stringContaining(join('playwright-report', 'index.html')) });
  expect((await show('playwright-report')).exitCode).toBe(0);
  expect((await show('elsewhere')).exitCode).toBe(1);
  expect((await show('--port=9323')).stderr).toContain('no server is needed');
});

test('--trace goes before the config', async ({ project }) => {
  const kept = async (command: string) => {
    await outcome(project, [command]);
    const attached = [];
    const visit = ({ suites = [], specs = [] }) => {
      for (const { title, tests } of specs) for (const { results } of tests) for (const { attachments, retry } of results) {
        attached.push(`${title}, try ${retry}: ${attachments.map(({ name }) => name).filter((name) => name === 'trace').join() || 'nothing'}`);
      }
      suites.forEach(visit);
    };
    visit(JSON.parse(project.read('report.json')));
    return `${command}\n${attached.sort().join('\n')}\n`;
  };
  const modes = ['on', 'off', 'on-first-retry', 'retain-on-failure', 'retain-on-first-failure', 'retain-on-failure-and-retries'];
  let all = '';
  for (const mode of modes) all += await kept(`first -g passes|flaky --no-deps --retries=1 --trace=${mode}`);
  expect(all).toMatchSnapshot(file('trace'));
});

for (const filters of ['', 'other second']) {
  test(`a setup that fails: everytest check ${filters}`, async ({ project }) => {
    expect(await outcome(project, [filters], { SETUP_FAILS: '1' })).toMatchSnapshot(file(`setup-fails ${filters}`));
  });
}

test.describe('--only-changed', () => {
  test.beforeEach(async ({ project }) => {
    project.write({ '.gitignore': 'node_modules\ncache\nplaces\nreport.json\ntest-results\n.everytest\n' });
    const git = ['git', '-c', 'user.name=Test', '-c', 'user.email=test@example.com', '-c', 'commit.gpgsign=false'];
    for (const step of [['init', '-q'], ['add', '.'], ['commit', '-qm', 'All']]) {
      expect(await project.run([...git, ...step])).toMatchObject({ exitCode: 0 });
    }
  });

  test('nothing changed', async ({ project }) => {
    expect(await outcome(project, ['--only-changed'])).toMatchSnapshot(file('only-changed nothing'));
  });

  for (const given of ['--only-changed', '--only-changed=HEAD other']) {
    test(`a helper changed: everytest check ${given}`, async ({ project }) => {
      project.edit('tests/support.ts', 'export', '// changed\nexport');
      expect(await outcome(project, [given])).toMatchSnapshot(file(`helper-changed ${given}`));
    });
  }
});
