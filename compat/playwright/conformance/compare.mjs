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
    ? [
        'aria.spec.ts › writes what is on the page', 'frames.spec.ts', 'handles.spec.ts', 'info.spec.ts',
        'matchers.spec.ts › properties of elements', 'matchers.spec.ts › classes', 'matchers.spec.ts › chosen options',
        'matchers.spec.ts › descriptions and complaints', 'pictures.spec.ts', 'slow.spec.ts › waits after what it does, not after what it reads',
        'time.spec.ts › counts a browser that the test starts itself', 'windows.spec.ts',
      ]
    : [];
// Playwright drives a Firefox that it has changed, EveryTest the one that everybody has.
const NAMED = {
  'Desktop Firefox': {
    'input.spec.ts › holds keys down': ['passed', 'failed', 'moves of the mouse have a detail of 1'],
    'input.spec.ts › clicks at a place, by force, or not at all': ['passed', 'failed', 'moves of the mouse have a detail of 1'],
    'input.spec.ts › drags and drops': ['passed', 'failed', 'nothing can be dragged without a screen'],
    'input.spec.ts › drags by hand': ['passed', 'failed', 'nothing can be dragged without a screen'],
    'session.spec.ts › reads, adds and clears cookies': ['failed', 'passed', "Playwright's Firefox says None for cookies that set no SameSite"],
    'session.spec.ts › stores a session and starts another one with it': ['failed', 'passed', "the first page is not in the history of Playwright's Firefox"],
    'settings.spec.ts › goes offline and back': ['failed', 'passed', "Playwright's Firefox still reaches this computer when it is offline"],
    'text.spec.ts › cuts, copies and pastes': ['failed', 'passed', "Playwright knows no clipboard permissions in Firefox"],
  },
};
const named = NAMED[process.env.COMPARED_DEVICE] ?? {};
// Playwright looks by the clock and types without waiting for the drawing. If it looks in the few milliseconds between an element
// and its drawing, it fails here and passes when it tries again.
const isByChance = (name) => name.startsWith('late.spec.ts') && reference.get(name) === 'flaky' && verdicts.get(name) === 'passed';
let differences = 0;
for (const name of new Set([...reference.keys(), ...verdicts.keys()])) {
  if (onlyNative.some((start) => name.startsWith(start))) continue;
  const [theirs, mine] = [reference.get(name), verdicts.get(name)];
  const [known, ours, reason] = named[name] ?? [theirs, theirs];
  if (theirs === known && mine === ours) {
    if (reason) console.log(`${name}\n    as known: ${reason}`);
    continue;
  }
  if (isByChance(name)) {
    console.log(`${name}: flaky in Playwright, which does not wait for the drawing`);
    continue;
  }
  differences++;
  console.log(`${name}\n    playwright: ${theirs}   everytest: ${mine}${reason ? `   known: ${known}, ${ours}` : ''}`);
}
console.log(`${reference.size} tests, ${differences} judged differently`);
process.exitCode = differences ? 1 : 0;
