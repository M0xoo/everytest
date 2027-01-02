// Runs this suite with Playwright and with EveryTest, and prints every test they judge differently.
// usage: node compare.mjs <everytest binary>   (with @playwright/test installed here)
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, rmSync } from 'node:fs';
import { stripVTControlCharacters } from 'node:util';
import * as api from '@playwright/test';
import { ERRORS, EXPORTS } from './tests/exported.mjs';

const directory = import.meta.dirname;
const run = (command, args) => {
  rmSync(`${directory}/.state`, { force: true });
  rmSync(`${directory}/.everytest/last-run.json`, { force: true });
  const { stdout, stderr } = spawnSync(command, args, { cwd: directory, encoding: 'utf8', maxBuffer: 1 << 28 });
  if (!existsSync(`${directory}/.state`)) console.log(`${command}: global teardown did not run`);
  return { stdout, stderr };
};

const reference = new Map();
/** What went wrong in every attempt of a test, by its name: a test that passes in the end says nothing of it otherwise. */
const wrong = { playwright: new Map(), everytest: new Map() };
const collect = (tool, suite, titles = []) => {
  for (const spec of suite.specs ?? []) {
    const attempts = spec.tests.flatMap(({ results }) => results.filter(({ status }) => status !== 'passed' && status !== 'skipped'));
    wrong[tool].set([spec.file, ...titles, spec.title].join(' › '), attempts);
  }
  for (const child of suite.suites ?? []) collect(tool, child, [...titles, child.title]);
};
const explain = (name) => {
  for (const [tool, tests] of Object.entries(wrong)) {
    for (const { status, retry, duration, errors } of tests.get(name) ?? []) {
      const said = errors.map(({ message, location }) => `${stripVTControlCharacters(message ?? '')}${location ? `\nat line ${location.line}` : ''}`);
      console.log(`    ${tool}, try ${retry + 1}, ${status} after ${duration} ms: ${said.join('\n').replaceAll('\n', '\n      ')}`);
    }
  }
};
const NAMES = { expected: 'passed', unexpected: 'failed', flaky: 'flaky', skipped: 'skipped' };
/** Where each test is, for a run of it alone. */
const places = new Map();
const visit = (suite, titles, found = reference) => {
  for (const spec of suite.specs ?? []) {
    for (const test of spec.tests) {
      const ran = test.results.some((result) => result.status !== 'skipped');
      const asked = test.annotations.some(({ type }) => type === 'skip' || type === 'fixme');
      const verdict = test.status === 'skipped' && !ran && !asked ? 'did_not_run' : NAMES[test.status];
      const name = [spec.file, ...titles, spec.title].join(' › ');
      found.set(name, verdict);
      places.set(name, `${spec.file}:${spec.line}`);
    }
  }
  for (const child of suite.suites ?? []) visit(child, [...titles, child.title], found);
};
// Pictures look different on every system, so Playwright stores the ones that both compare with.
const playwright = ['node_modules/@playwright/test/cli.js', 'test'];
run(process.execPath, [...playwright, 'pictures', '--update-snapshots=missing']);
const theirs = run(process.execPath, playwright);
for (const file of JSON.parse(theirs.stdout).suites) {
  visit(file, []);
  collect('playwright', file);
}
// Two runs that both end at once agree on every test.
if (![...reference.values()].includes('passed')) throw new Error(`nothing passes with Playwright\n${theirs.stdout.slice(-2000)}${theirs.stderr}`);

// What Playwright cannot store there, EveryTest does.
if (process.env.COMPARED_DEVICE === 'Desktop Firefox') run(process.argv[2], ['check', 'pictures', '--update-snapshots=missing']);
const mine = run(process.argv[2], ['check', ...process.argv.slice(3)]);
if (!existsSync(`${directory}/.everytest/last-run.json`)) throw new Error(mine.stdout + mine.stderr);
// Another reporter may have been asked for.
if (mine.stdout.startsWith('{')) for (const file of JSON.parse(mine.stdout).suites) collect('everytest', file);
const verdicts = new Map(
  JSON.parse(readFileSync(`${directory}/.everytest/last-run.json`, 'utf8')).tests.map(({ title, verdict }) => {
    return [[title.match(/(?:tests\/)?([\w.-]+\.(?:tsx?|mjs)):\d+/)[1], title.split(' › ').slice(2).join(' › ')].join(' › '), verdict];
  }),
);
// Only the engine itself is built further, not the way tests run in Node.
const onlyNative =
  process.env.EVERYTEST_RUNTIME === 'node'
    ? [
        'aria.spec.ts › writes what is on the page', 'info.spec.ts', 'pictures.spec.ts',
        'slow.spec.ts › waits after what it does, not after what it reads', 'time.spec.ts › counts a browser that the test starts itself',
      ]
    : [];
// Playwright drives a Firefox that it has changed, EveryTest the one that everybody has.
const NAMED = {
  'Desktop Firefox': {
    ...Object.fromEntries(
      Array.from({ length: 12 }, (_, i) => [
        `console-more.spec.ts › heard before the step is over ${i}`, ['failed', 'passed', "Playwright's Firefox does not write objects out"],
      ]),
    ),
    'input.spec.ts › holds keys down': ['passed', 'failed', 'moves of the mouse have a detail of 1'],
    'input.spec.ts › clicks at a place, by force, or not at all': ['passed', 'failed', 'moves of the mouse have a detail of 1'],
    'input.spec.ts › drags and drops': ['passed', 'failed', 'nothing can be dragged without a screen'],
    'input.spec.ts › drags by hand': ['passed', 'failed', 'nothing can be dragged without a screen'],
    'pictures.spec.ts › compares with stored pictures': ['failed', 'passed', "Playwright's Firefox takes no pictures without a background"],
    'session.spec.ts › reads, adds and clears cookies': ['failed', 'passed', "Playwright's Firefox says None for cookies that set no SameSite"],
    'session.spec.ts › stores a session and starts another one with it': ['failed', 'passed', "the first page is not in the history of Playwright's Firefox"],
    'settings.spec.ts › goes offline and back': ['failed', 'passed', "Playwright's Firefox still reaches this computer when it is offline"],
    'text.spec.ts › cuts, copies and pastes': ['failed', 'passed', "Playwright knows no clipboard permissions in Firefox"],
  },
};
const named = NAMED[process.env.COMPARED_DEVICE] ?? {};
// Playwright looks by the clock and types without waiting for the drawing. If it looks in the few milliseconds between an element
// and its drawing, it fails here and passes when it tries again.
// So does a check that nobody waits for, if its page closes before its first look.
// And so does a click in a tab in the background, which may draw too little for it to see that the button stands still.
const mayBeFlaky = ['late.spec.ts', 'front.spec.ts › clicks in a tab in the background'];
const isByChance = (name) =>
  verdicts.get(name) === 'passed' &&
  ((mayBeFlaky.some((start) => name.startsWith(start)) && reference.get(name) === 'flaky') || name.startsWith('not-awaited.spec.ts'));
/**
 * Whether Playwright passes at once when it has the machine for itself. A shared machine stands still for seconds at times, and then
 * Playwright needs a second try. What fails at first for a reason of its own does so again.
 */
const passesAlone = (name) => {
  const alone = new Map();
  const { stdout } = run(process.execPath, [...playwright, places.get(name), '--workers=1']);
  for (const file of JSON.parse(stdout).suites) visit(file, [], alone);
  return alone.get(name) === 'passed';
};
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
    console.log(`${name}: ${reference.get(name)} in Playwright, by chance`);
    explain(name);
    continue;
  }
  if (reference.get(name) === 'flaky' && verdicts.get(name) === 'passed' && passesAlone(name)) {
    console.log(`${name}: flaky in Playwright, which passes it at once when it runs alone`);
    explain(name);
    continue;
  }
  differences++;
  console.log(`${name}\n    playwright: ${theirs}   everytest: ${mine}${reason ? `   known: ${known}, ${ours}` : ''}`);
  explain(name);
}
const unlisted = [...Object.keys(api).filter((name) => !EXPORTS.includes(name)), ...Object.keys(api.errors).filter((name) => !ERRORS.includes(name))];
if (unlisted.length) console.log(`Playwright exports more than tests/exported.mjs lists: ${unlisted.join(', ')}`);
console.log(`${reference.size} tests, ${differences} judged differently`);
process.exitCode = differences || unlisted.length ? 1 : 0;
