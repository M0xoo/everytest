// Runs a small suite with every command line option, in Playwright and in EveryTest, and prints what differs: which
// tests ran, how they ended, what they saw, and the exit code.
// usage: node options.mjs <everytest binary>   (with @playwright/test installed here)
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const everytest = resolve(process.argv[2]);
const playwright = resolve(import.meta.dirname, 'node_modules/.bin/playwright');
const directory = join(import.meta.dirname, 'options');
const last = join(directory, '.everytest/last-run.json');

const CASES = [
  [''],
  ['first'],
  ['FIRST'],
  ['f.*t\\.spec'],
  ['second.spec.ts:4'],
  ['second.spec.ts', 'first.spec.ts:5'],
  ['other'],
  ['nowhere'],
  ['nowhere --pass-with-no-tests'],
  ['--project=other'],
  ['--project=OTHER'],
  ['--project=s*'],
  ['--project=nobody'],
  ['--project=setup'],
  ['--project=cleanup'],
  ['second --no-deps'],
  ['--no-deps'],
  ['-g @quick'],
  ['--grep=quick --grep-invert=two'],
  ['-G quick'],
  ['first --retries=1'],
  ['first -g flaky --retries=1'],
  ['first -g flaky --retries=1 --fail-on-flaky-tests'],
  ['first --timeout=300'],
  ['first --timeout=0'],
  ['first --ignore-snapshots'],
  ['second --repeat-each=3'],
  ['first -g where --repeat-each=2 --output=elsewhere'],
  ['second --fully-parallel'],
  ['second -x'],
  ['first -x -j1'],
  ['first --max-failures=1 --workers=1'],
  ['--shard=1/3'],
  ['--shard=2/3'],
  ['--shard=3/3'],
  ['--shard=1/2 --fully-parallel'],
  ['--shard=2/2 --fully-parallel'],
  ['--shard=9/9'],
  ['--forbid-only'],
  ['--quiet second'],
  ['first -g while --global-timeout=60000'],
  ['first', '--last-failed'],
  ['second', '--last-failed'],
  ['--only-changed'],
  ['--only-changed', { CHANGES: 'tests/support.ts' }],
  ['--only-changed=HEAD other', { CHANGES: 'tests/support.ts' }],
  ['first -g while --no-deps --global-timeout=500'],
  ['', { SETUP_FAILS: '1' }],
  ['other second', { SETUP_FAILS: '1' }],
];

const NAMES = { expected: 'passed', unexpected: 'failed', flaky: 'flaky', skipped: 'skipped' };

function run(command, options, environment) {
  const places = mkdtempSync(join(tmpdir(), 'options-'));
  const env = { ...process.env, NO_COLOR: '1', PLACES: places, ...environment };
  const { stdout, stderr, status } = spawnSync(command[0], [...command.slice(1), ...options.split(' ').filter(Boolean)], { cwd: directory, env, encoding: 'utf8' });
  const saw = Object.fromEntries(readdirSync(places).sort().map((name) => [name, readFileSync(join(places, name), 'utf8')]));
  rmSync(places, { recursive: true });
  return { said: stdout + stderr, stdout, status, saw };
}

function theirs(options, environment) {
  const { stdout, status, saw } = run([playwright, 'test'], options, { ...environment, REPORT: '1' });
  const tests = [];
  const visit = (suite, titles) => {
    for (const spec of suite.specs ?? []) {
      for (const test of spec.tests) {
        const ran = test.results.some((result) => result.status !== 'skipped');
        const asked = test.annotations.some(({ type }) => type === 'skip' || type === 'fixme');
        const verdict = test.status === 'skipped' && !ran && !asked ? 'did_not_run' : NAMES[test.status];
        tests.push(`${[test.projectName, ...titles, spec.title].join(' › ')} ${verdict}`);
      }
    }
    for (const child of suite.suites ?? []) visit(child, [...titles, child.title]);
  };
  const report = stdout.slice(stdout.indexOf('{\n'));
  for (const file of report ? JSON.parse(report).suites : []) visit(file, [file.title]);
  return { tests, status, saw };
}

function ours(options, environment) {
  const before = existsSync(last) ? readFileSync(last) : undefined;
  if (!options.includes('--last-failed')) rmSync(last, { force: true });
  const { said, status, saw } = run([everytest, 'check', '--no-session'], options, environment);
  const after = existsSync(last) ? readFileSync(last) : undefined;
  const report = after && !(before && options.includes('--last-failed') && after.equals(before)) ? JSON.parse(after).tests : [];
  const tests = report.map(({ id, verdict }) => `${id.replace('tests/', '')} ${verdict}`);
  return { tests, status, saw, said };
}

let differences = 0;
for (const parts of CASES) {
  const environment = typeof parts.at(-1) === 'object' ? parts.at(-1) : {};
  const steps = parts.filter((part) => typeof part === 'string');
  // Several files are one command; a last run needs one before it.
  const commands = steps.at(-1) === '--last-failed' ? steps : [steps.join(' ')];
  const changed = environment.CHANGES && join(directory, environment.CHANGES);
  const original = changed && readFileSync(changed);
  if (changed) writeFileSync(changed, `${original}// changed\n`);
  const [reference, result] = [theirs, ours].map((judge) => commands.map((options) => judge(options, environment)).at(-1));
  if (changed) writeFileSync(changed, original);
  // Only the engine itself is built further, not the way tests run in Node.
  if (process.env.EVERYTEST_RUNTIME === 'node') {
    if (steps.includes('first --ignore-snapshots')) continue;
    reference.saw = result.saw = undefined;
  }
  const shown = ({ tests, status, saw }) => JSON.stringify({ status, tests: [...tests].sort(), saw }, undefined, 1);
  if (shown(reference) === shown(result)) continue;
  differences++;
  const only = (a, b) => a.tests.filter((test) => !b.tests.includes(test));
  console.log(`${commands.join(' && ') || '(nothing)'} ${JSON.stringify(environment)}
    exit code: playwright ${reference.status}, everytest ${result.status}; tests: ${reference.tests.length}, ${result.tests.length}
    only playwright: ${only(reference, result).join(', ')}
    only everytest: ${only(result, reference).join(', ')}
    saw: ${JSON.stringify(reference.saw)} ${JSON.stringify(result.saw)}${reference.status === result.status ? '' : `\n${result.said.slice(0, 600)}`}`);
}
console.log(`${CASES.length} command lines, ${differences} understood differently`);
process.exitCode = differences ? 1 : 0;
