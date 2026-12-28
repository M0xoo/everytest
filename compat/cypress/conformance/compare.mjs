// Runs this suite with Cypress and with EveryTest, and prints every test that ends or sees something differently.
// usage: node compare.mjs <everytest binary> [--known <file>]   (with Cypress installed here)
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { serve } from './server.mjs';

const directory = import.meta.dirname;
const [binary, option, known] = process.argv.slice(2);
if (!binary || (option && option !== '--known')) throw new Error('usage: node compare.mjs <everytest binary> [--known <file>]');
const output = process.env.OUTPUT ?? tmpdir();
const read = (path) => JSON.parse(readFileSync(path, 'utf8'));

// Cypress says "pending" for a test that is marked, and "skipped" for one that a failed hook left out.
const STATES = { expected: 'passed', unexpected: 'failed', flaky: 'passed', skipped: 'left out', pending: 'left out' };
/** What is said in the first paragraph, without colours, times and the place in the code. */
const said = (error) =>
  error
    ?.replace(/\u001b\[[\d;]*m/g, '')
    .split(/\n\s+at |\n\n/)[0]
    .replace(/after \d+ms/g, 'after …ms')
    .trim() ?? null;

function cypress() {
  const path = join(output, 'cypress.json');
  const { status, stderr } = spawnSync('node', ['run.mjs', path], { cwd: directory, encoding: 'utf8', maxBuffer: 1 << 28 });
  if (!existsSync(path)) throw new Error(`Cypress did not finish (${status}): ${stderr}`);
  const { version, tests, seen } = read(path);
  const ends = Object.entries(tests).map(([name, { state, error }]) => [name, { state: STATES[state] ?? state, error: said(error) }]);
  return { version, tests: new Map(ends), seen };
}

async function everytest() {
  const facts = join(output, 'everytest.facts');
  const report = join(output, 'everytest.json');
  for (const path of [facts, report]) rmSync(path, { force: true });
  const close = await serve([4600, 4601]);
  const env = { ...process.env, FACTS: facts, CYPRESS_FROM_SHELL: 'shell', PLAYWRIGHT_JSON_OUTPUT_FILE: report };
  let text = '';
  const child = spawn(binary, ['check', '--reporter', 'json'], { cwd: directory, env });
  for (const stream of [child.stdout, child.stderr]) stream.setEncoding('utf8').on('data', (more) => (text += more));
  await new Promise((resolve) => child.on('close', resolve));
  close();
  writeFileSync(join(output, 'everytest.txt'), text);
  if (!existsSync(report)) throw new Error(`EveryTest wrote no report:\n${text}`);
  const { suites, errors } = read(report);
  for (const { message } of errors) console.log(`EveryTest: ${message}`);
  const tests = new Map();
  const visit = (suite, titles) => {
    for (const { title, tests: found } of suite.specs ?? []) {
      const [{ status, results }] = found;
      const error = results.at(-1)?.errors?.[0]?.message;
      tests.set([...titles, title].join(' › '), { state: STATES[status], error: said(error) });
    }
    for (const child of suite.suites ?? []) visit(child, [...titles, child.title]);
  };
  for (const suite of suites) visit(suite, [suite.title.split('/').at(-1)]);
  const lines = existsSync(facts) ? readFileSync(facts, 'utf8').trim().split('\n') : [];
  return { tests, seen: lines.filter(Boolean).map((line) => JSON.parse(line)) };
}

const theirs = cypress();
const mine = await everytest();

/** What differs from run to run in Cypress itself. */
const settled = (value) =>
  JSON.stringify(value)
    .replace(/after \d+ms/g, 'after …ms')
    .replaceAll(directory, '')
    .replace(/"(expiry|duration|timeStamp|startedAt|endedAt)":[\d.]+/g, '"$1":0');
const bySight = (seen) => new Map(seen.map(({ title, attempt = 0, facts }) => [`${title} #${attempt}`, facts.map(settled)]));

const listed = known ? read(known) : {};
const differs = new Map();
const differ = (name, text) => differs.set(name, [...(differs.get(name) ?? []), text]);
const short = (text) => (text === undefined || text === null ? 'nothing' : text.length > 400 ? `${text.slice(0, 400)}…` : text);

let wordings = 0;
for (const name of new Set([...theirs.tests.keys(), ...mine.tests.keys()])) {
  const [cypress, everytest] = [theirs.tests.get(name), mine.tests.get(name)];
  if (cypress?.state !== everytest?.state) {
    differ(name, `cypress: ${cypress?.state ?? 'no such test'}   everytest: ${everytest?.state ?? 'no such test'}\n      ${short(everytest?.error ?? cypress?.error)}`);
  } else if (cypress.error !== everytest.error) {
    wordings++;
    differ(name, `fails with other words\n      cypress:   ${short(cypress.error)}\n      everytest: ${short(everytest.error)}`);
  }
}
const [theirSight, mySight] = [bySight(theirs.seen), bySight(mine.seen)];
const names = new Map([...theirs.tests.keys()].map((name) => [name.split(' › ').slice(1).join(' '), name]));
for (const [key, facts] of theirSight) {
  const name = names.get(key.replace(/ #\d+$/, '')) ?? key;
  const others = mySight.get(key);
  if (!others) {
    differ(name, `${key}: EveryTest saw nothing`);
    continue;
  }
  for (let index = 0; index < Math.max(facts.length, others.length); index++) {
    if (facts[index] !== others[index]) differ(name, `sees something else\n      cypress:   ${short(facts[index])}\n      everytest: ${short(others[index])}`);
  }
}
for (const key of mySight.keys()) if (!theirSight.has(key)) differ(key, 'only EveryTest got here');

let unexpected = 0;
for (const [name, texts] of differs) {
  if (listed[name]) continue;
  unexpected++;
  console.log(`${name}\n    ${texts.join('\n    ')}`);
}
const gone = Object.keys(listed).filter((name) => !differs.has(name));
for (const name of gone) console.log(`${name}: is listed as different, but is the same now`);
const total = theirs.tests.size;
const same = [...theirs.tests.keys()].filter((name) => !differs.has(name)).length;
const judged = [...theirs.tests].filter(([name, { state }]) => mine.tests.get(name)?.state === state).length;
console.log(`Cypress ${theirs.version}: ${total} tests, ${judged} end the same, ${same} also say and see the same (${wordings} fail with other words)`);
writeFileSync(join(output, 'differences.json'), JSON.stringify(Object.fromEntries(differs), null, 1));
process.exitCode = unexpected || gone.length || !total ? 1 : 0;
