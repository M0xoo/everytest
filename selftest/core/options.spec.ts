// Runs a small suite with every option of the command line: which tests run, how they end, what they see, and the exit code.
import { mkdirSync, readdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { expect, Project, test } from '../project';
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
  'first -g while --no-deps --global-timeout=500',
  ['first', '--last-failed'],
  ['second', '--last-failed'],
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
