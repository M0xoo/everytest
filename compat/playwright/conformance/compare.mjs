// Runs this suite with Playwright and with EveryTest, and prints every test they judge differently.
// usage: node compare.mjs <everytest binary>   (with @playwright/test installed here)
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, rmSync } from 'node:fs';

const directory = import.meta.dirname;
const run = (command, args) => {
  rmSync(`${directory}/.state`, { force: true });
  rmSync(`${directory}/.everytest/last-run.json`, { force: true });
  const { stdout, stderr } = spawnSync(command, args, { cwd: directory, encoding: 'utf8', maxBuffer: 1 << 28 });
  if (!existsSync(`${directory}/.state`)) console.log(`${command}: global teardown did not run`);
  return { stdout, stderr };
};

const reference = new Map();
const NAMES = { expected: 'passed', unexpected: 'failed', flaky: 'flaky', skipped: 'skipped' };
const visit = (suite, titles) => {
  for (const spec of suite.specs ?? []) {
    for (const test of spec.tests) {
      const ran = test.results.some((result) => result.status !== 'skipped');
      const asked = test.annotations.some(({ type }) => type === 'skip' || type === 'fixme');
      const verdict = test.status === 'skipped' && !ran && !asked ? 'did_not_run' : NAMES[test.status];
      reference.set([spec.file, ...titles, spec.title].join(' › '), verdict);
    }
  }
  for (const child of suite.suites ?? []) visit(child, [...titles, child.title]);
};
// Pictures look different on every system, so Playwright stores the ones that both compare with.
run('node_modules/.bin/playwright', ['test', 'pictures', '--update-snapshots=missing']);
const theirs = run('node_modules/.bin/playwright', ['test']);
for (const file of JSON.parse(theirs.stdout).suites) visit(file, []);
// Two runs that both end at once agree on every test.
if (![...reference.values()].includes('passed')) throw new Error(`nothing passes with Playwright\n${theirs.stdout.slice(-2000)}${theirs.stderr}`);

const mine = run(process.argv[2], ['check', ...process.argv.slice(3)]);
if (!existsSync(`${directory}/.everytest/last-run.json`)) throw new Error(mine.stdout + mine.stderr);
const verdicts = new Map(
  JSON.parse(readFileSync(`${directory}/.everytest/last-run.json`, 'utf8')).tests.map(({ title, verdict }) => {
    return [[title.match(/(?:tests\/)?([\w.-]+\.(?:tsx?|mjs)):\d+/)[1], title.split(' › ').slice(2).join(' › ')].join(' › '), verdict];
  }),
);
// Only the engine itself is built further, not the way tests run in Node.
const onlyNative =
  process.env.EVERYTEST_RUNTIME === 'node'
    ? ['answers', 'aria', 'cdp', 'frames', 'handles', 'info', 'launch', 'matchers', 'navigation', 'pictures', 'selectors', 'slow', 'text', 'windows'].map((name) => `${name}.spec.ts`)
    : [];
let differences = 0;
for (const name of new Set([...reference.keys(), ...verdicts.keys()])) {
  if (onlyNative.some((file) => name.startsWith(file))) continue;
  if (reference.get(name) === verdicts.get(name)) continue;
  differences++;
  console.log(`${name}\n    playwright: ${reference.get(name)}   everytest: ${verdicts.get(name)}`);
}
console.log(`${reference.size} tests, ${differences} judged differently`);
process.exitCode = differences ? 1 : 0;
