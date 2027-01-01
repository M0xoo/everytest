// What each test makes the servers do that the tests start themselves, heard in those servers. The suite runs as a whole, one test at a
// time, and what was heard belongs to the test that ran then.
// node suite-run.mjs <recipe.json> <rounds> <everytest> <everytest with planted actions that do nothing>; SHARD: a part of the tests
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { compare } from './heard.mjs';

const ACTIONS = ['click', 'fill', 'hover', 'type', 'dispatchEvent'];
const [recipeFile, rounds, binary, planted] = [process.argv[2], Number(process.argv[3]), resolve(process.argv[4]), resolve(process.argv[5])];
const recipe = JSON.parse(readFileSync(recipeFile, 'utf8'));
const folder = resolve('project');
const [seenFile, report, plantLog] = ['seen.jsonl', 'report.json', 'plant.log'].map((name) => resolve(name));
const env = { ...process.env, CI: '1', NO_COLOR: '1', ...recipe.env };
mkdirSync(folder, { recursive: true });
env.PATH = `${join(folder, 'node_modules/.bin')}:${env.PATH}`;
const run = (command) => {
  if (spawnSync('bash', ['-ec', command], { cwd: folder, env, stdio: ['ignore', 'inherit', 'inherit'] }).status) throw new Error(`${command} failed`);
};
run(`git init -q . && git fetch -q --depth=1 https://github.com/${recipe.repo} ${recipe.commit} && git checkout -q FETCH_HEAD`);
for (const command of [...recipe.install, 'playwright install --with-deps chromium']) run(command);

const all = (suite, titles = []) => [
  ...(suite.specs ?? []).flatMap(({ title, tests }) => tests.map((test) => ({ name: `[${test.projectName}] ${[...titles, title].join(' > ')}`, test }))),
  ...(suite.suites ?? []).flatMap((child) => all(child, [...titles, child.title])),
];
const lines = (file) => (existsSync(file) ? readFileSync(file, 'utf8').split('\n').filter(Boolean) : []);

function play(tool, action) {
  writeFileSync(seenFile, '');
  for (const file of [report, plantLog]) rmSync(file, { force: true });
  const [command, ...before] = tool === 'playwright' ? ['playwright', 'test'] : [tool, 'check', '--no-session'];
  const args = [...before, ...recipe.projects.map((name) => `--project=${name}`), '--retries=0', '--workers=1', '--reporter=json', `--shard=${process.env.SHARD}`, ...(action ? ['--timeout=45000'] : [])];
  const began = Date.now();
  const { stdout, stderr, status } = spawnSync(command, args, {
    cwd: folder, encoding: 'utf8', maxBuffer: 1 << 30, timeout: 40 * 60_000, killSignal: 'SIGINT',
    env: { ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: report, SEEN_FILE: seenFile, NODE_OPTIONS: `--require ${join(import.meta.dirname, 'heard.cjs')}`, ...(action && { PLANTED: action, PLANT_LOG: plantLog }) },
  });
  if (!existsSync(report)) throw new Error(`${tool} wrote no report, ended with ${status}\n${(stdout + stderr).slice(-3000)}`);
  const tests = JSON.parse(readFileSync(report, 'utf8')).suites.flatMap((suite) => all(suite)).map(({ name, test }) => {
    const last = test.results.at(-1);
    const verdict = test.status === 'skipped' ? 'skipped' : test.status === 'expected' ? 'passed' : (last?.status ?? 'did not run');
    return { name, verdict, start: Date.parse(last?.startTime) };
  });
  const ran = tests.filter(({ verdict }) => !['skipped', 'did not run'].includes(verdict)).sort((a, b) => a.start - b.start);
  if (ran.some(({ start }) => Number.isNaN(start))) throw new Error(`${tool} does not tell when a test started`);
  const heard = lines(seenFile).map((line) => JSON.parse(line)).sort((a, b) => a.at - b.at || a.number - b.number);
  const plants = lines(plantLog).map((line) => Number(line.split(' ')[1]));
  ran.forEach((test, index) => {
    const isInside = (at) => at >= test.start && at < (ran[index + 1]?.start ?? Infinity);
    test.requests = heard.filter(({ at }) => isInside(at));
    test.planted = plants.filter(isInside).length;
    test.next = ran[index + 1];
  });
  const counts = {};
  for (const { verdict } of tests) counts[verdict] = (counts[verdict] ?? 0) + 1;
  const early = heard.filter(({ at }) => at < ran[0]?.start).length;
  console.log(`ROUND ${action ? `${action} left out` : tool === 'playwright' ? tool : 'everytest'}: ${JSON.stringify(counts)}, ${heard.length} requests, ${early} before the first test, ${((Date.now() - began) / 1000).toFixed(0)} s`);
  if (tool === binary) for (const [, why] of (stdout + stderr).matchAll(/Node goes on with a test file[^\n]*\n((?: {4}[^\n]*\n)+)/g)) console.log(`NODE ${why.trim().replace(/\s+/g, ' ')}`);
  return new Map(tests.map((test) => [test.name, test]));
}

const [theirs, mine] = [[], []];
for (let round = 0; round < rounds; round++) {
  for (const isMine of round % 2 ? [true, false] : [false, true]) (isMine ? mine : theirs).push(play(isMine ? binary : 'playwright'));
}
const names = [...new Set([...theirs, ...mine].flatMap((round) => [...round.keys()]))];
// Reports tell the start in whole milliseconds: what was heard at that moment goes to the one of the two tests that asks for it in Playwright.
for (const round of mine) {
  for (const test of round.values()) {
    if (!test.next) continue;
    const { next } = test;
    const [before, after] = [test, next].map(({ name }) => theirs.map((each) => each.get(name)?.requests ?? []));
    const wrong = (a, b) => compare(before, a).problems.length + compare(after, b).problems.length;
    const isNear = (request) => request && Math.abs(request.at - next.start) <= 2;
    const moves = [
      [next.requests[0], () => [[...test.requests, next.requests[0]], next.requests.slice(1)]],
      [test.requests.at(-1), () => [test.requests.slice(0, -1), [test.requests.at(-1), ...next.requests]]],
    ];
    for (const [request, move] of moves) {
      if (!isNear(request)) continue;
      const [a, b] = move();
      if (wrong(a, b) >= wrong(test.requests, next.requests)) continue;
      console.log(`MOVED ${request.method} ${request.url}, heard ${request.at - next.start} ms after the start of ${next.name}, to the other test`);
      [test.requests, next.requests] = [a, b];
      break;
    }
  }
}
const count = { same: 0, end: 0, varies: 0, different: 0, skipped: 0, silent: 0 };
const judged = new Map();
for (const name of names) {
  const [a, b] = [theirs, mine].map((each) => each.map((round) => round.get(name)));
  const verdicts = [a, b].map((each) => each.map((test) => test?.verdict ?? 'missing'));
  if (verdicts.flat().every((verdict) => verdict === 'skipped')) {
    count.skipped++;
    continue;
  }
  if (!verdicts.flat().every((verdict) => verdict === 'passed')) {
    count.different++;
    console.log(`TEST NOT COMPARED ${name}: playwright ${verdicts[0]} everytest ${verdicts[1]}`);
    continue;
  }
  const requests = a.map((test) => test.requests);
  judged.set(name, requests);
  const found = b.map((test) => compare(requests, test.requests));
  const kind = ['different', 'varies', 'end', 'same'].find((one) => found.some((round) => round.kind === one));
  count[kind]++;
  const [{ steady, unsteady, isOrdered }] = found;
  if (!steady) count.silent++;
  console.log(`TEST ${{ same: 'same', end: 'SAME BUT FOR THE END', varies: 'VARIES BY ITSELF', different: 'DIFFERENT' }[kind]} ${name}: ${steady} requests${isOrdered ? ' in order' : ''}, ${unsteady} that differ between Playwright's own rounds`);
  found.forEach(({ problems, extras }, round) => {
    for (const problem of problems.slice(0, 5)) console.log(`  round ${round}: ${problem.slice(0, 500)}`);
    if (extras.length) console.log(`  EXTRA round ${round}: ${extras.length}, ${extras.slice(0, 3).join('; ').slice(0, 300)}`);
  });
}
console.log(`EFFECT the same in ${count.same} of ${names.length} tests, ${count.end} but for what came at the end, ${count.varies} that vary in Playwright too, ${count.different} different or not compared, ${count.skipped} skipped in both, ${count.silent} without a steady request; ${rounds} rounds each`);

for (const action of ACTIONS) {
  const round = play(planted, action);
  const seen = { used: 0, effect: 0, verdict: 0, neither: 0 };
  for (const [name, test] of round) {
    if (!test.planted || !judged.has(name)) continue;
    seen.used++;
    const { kind } = compare(judged.get(name), test.requests);
    const hasEffect = kind === 'different';
    const isRed = test.verdict !== 'passed';
    if (hasEffect) seen.effect++;
    if (isRed) seen.verdict++;
    if (!hasEffect && !isRed) {
      seen.neither++;
      console.log(`UNNOTICED ${action} ${name}: left out ${test.planted}`);
    }
  }
  console.log(`PLANTED ${action}: used by ${seen.used} tests, another effect in ${seen.effect}, the test itself failed in ${seen.verdict}, noticed by neither in ${seen.neither}`);
}
if (count.different) process.exitCode = 1;
