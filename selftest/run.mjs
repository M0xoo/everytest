// Tests EveryTest with EveryTest. Every folder here is a part, and is run by a build that is known to work.
// usage: node selftest/run.mjs [part...] [-- options of `everytest check`]
//        node selftest/run.mjs --but part... [-- options]   all parts but these
//        node selftest/run.mjs --judge                      only builds the build that judges
//   EVERYTEST_UNDER_TEST  the build to test, target/release/everytest if nothing is said
//   EVERYTEST_RUNNER      the build that judges it, the commit in selftest/runner if nothing is said
import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, realpathSync } from 'node:fs';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const suffix = process.platform === 'win32' ? '.exe' : '';
const given = process.argv.slice(2);
const end = given.includes('--') ? given.indexOf('--') : given.length;
const options = given.slice(end + 1);
if (given[0] === '--judge') {
  knownGood();
  process.exit();
}
const isBut = given[0] === '--but';
const named = given.slice(isBut ? 1 : 0, end);
const isNamed = named.length > 0 && !isBut;

const all = readdirSync(import.meta.dirname).filter((name) => existsSync(join(import.meta.dirname, name, 'everytest.config.ts')));
// Studio only runs on a Mac, and needs its own app and a newer runner: .github/workflows/studio.yml has both.
// The services need their servers and clients: .github/workflows/services.yml has them.
const parts = isNamed ? named : all.filter((part) => part !== 'studio' && part !== 'services' && !named.includes(part));
if (!isNamed) console.log('without studio and services, which run only when they are named');
const unknown = named.filter((part) => !all.includes(part));
if (unknown.length) fail(`there is no part ${unknown.join(', ')}; there is ${all.join(', ')}`);

const tested = resolve(process.env.EVERYTEST_UNDER_TEST ?? join(root, `target/release/everytest${suffix}`));
if (!existsSync(tested)) fail(`${tested} is not there: cargo build --release`);
const runner = resolve(process.env.EVERYTEST_RUNNER ?? knownGood());
// A broken build must not judge itself, whatever it is called.
if (realpathSync(runner) === realpathSync(tested) || readFileSync(runner).equals(readFileSync(tested))) {
  fail(`${runner} and ${tested} are the same build, which cannot judge itself`);
}

const env = { ...process.env, EVERYTEST_UNDER_TEST: tested };
// Who names a part wants it tested: then what it needs has to be there.
if (isNamed) env.SELFTEST_NAMED = '1';
delete env.EVERYTEST_RUNTIME;
console.log(`${version(runner)} tests ${version(tested)}`);
const outcomes = parts.map((part) => {
  console.log(`\n${part}`);
  const began = Date.now();
  const cwd = join(import.meta.dirname, part);
  const { status } = spawnSync(runner, ['check', '--no-session', ...options], { cwd, env, stdio: 'inherit' });
  return { part, passed: status === 0, seconds: (Date.now() - began) / 1000 };
});
console.log(`\n${outcomes.map(({ part, passed, seconds }) => `${passed ? '✓' : '✗'} ${part} ${seconds.toFixed(1)}s`).join('\n')}`);
process.exitCode = outcomes.every(({ passed }) => passed) ? 0 : 1;

/** Builds the commit in selftest/runner, unless that was done before. */
function knownGood() {
  const commit = readFileSync(join(import.meta.dirname, 'runner'), 'utf8').trim();
  const place = join(root, 'target/selftest', commit);
  const binary = join(place, `everytest${suffix}`);
  if (existsSync(binary)) return binary;
  console.log(`building ${commit}, which judges the others`);
  const source = join(root, 'target/selftest/source');
  const run = (command, args, cwd = root) => execFileSync(command, args, { cwd, stdio: 'inherit' });
  if (spawnSync('git', ['cat-file', '-e', `${commit}^{commit}`], { cwd: root }).status) run('git', ['fetch', '--depth=1', 'origin', commit]);
  if (existsSync(source)) run('git', ['worktree', 'remove', '--force', source]);
  run('git', ['worktree', 'add', '--detach', source, commit]);
  run('cargo', ['build', '--release', '--locked'], source);
  mkdirSync(place, { recursive: true });
  const built = join(source, 'target/release');
  const programs = readdirSync(built).filter((name) => /^everytest(-\w+)?(\.exe)?$/.test(name));
  // The program itself comes last, as it says that all is there.
  for (const name of programs.sort().reverse()) copyFileSync(join(built, name), join(place, name));
  run('git', ['worktree', 'remove', '--force', source]);
  return binary;
}

function version(binary) {
  return `${binary} (${execFileSync(binary, ['--version'], { encoding: 'utf8' }).trim()})`;
}

function fail(reason) {
  console.error(`Error: ${reason}`);
  process.exit(1);
}
