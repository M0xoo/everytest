// What each test makes a project's server do, heard in the server itself. One test runs at a time, in both tools.
// node server-run.mjs <recipe.json> <rounds> <everytest> <everytest with planted actions that do nothing>
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { compare } from './heard.mjs';

const ACTIONS = ['click', 'selectOption', 'fill', 'press', 'hover'];
const [recipeFile, rounds, binary, planted] = [process.argv[2], Number(process.argv[3]), resolve(process.argv[4]), resolve(process.argv[5])];
const recipe = JSON.parse(readFileSync(recipeFile, 'utf8'));
const checkout = resolve('project');
const folder = join(checkout, recipe.folder ?? '');
const [seenFile, report, plantLog, serverLog] = ['seen.jsonl', 'report.json', 'plant.log', 'server.log'].map((name) => resolve(name));
const { CI, GITHUB_ACTIONS, ...rest } = process.env;
const env = { ...rest, NO_COLOR: '1', ...recipe.env };
mkdirSync(checkout, { recursive: true });
const programs = [];
for (let at = folder; at.startsWith(checkout); at = dirname(at)) programs.push(join(at, 'node_modules/.bin'));
env.PATH = [...programs, env.PATH].join(':');
const run = (command, cwd) => {
  if (spawnSync('bash', ['-ec', command], { cwd, env: { ...env, CI: '1' }, stdio: ['ignore', 'inherit', 'inherit'] }).status) throw new Error(`${command} failed`);
};
run(`git init -q . && git fetch -q --depth=1 https://github.com/${recipe.repo} ${recipe.commit} && git checkout -q FETCH_HEAD`, checkout);
for (const command of recipe.install) run(command, folder);
run('playwright install --with-deps chromium', folder);

writeFileSync(seenFile, '');
spawn('bash', ['-c', `exec pnpm start > ${serverLog} 2>&1`], {
  cwd: folder, detached: true, stdio: 'ignore',
  env: { ...env, PORT: '3000', SEEN_FILE: seenFile, NODE_OPTIONS: `--require ${join(import.meta.dirname, 'heard.cjs')}` },
}).unref();
for (let tries = 0; !(await fetch('http://localhost:3000/').then(({ ok }) => ok, () => false)); tries++) {
  if (tries > 60) throw new Error(`the project's server does not answer\n${readFileSync(serverLog, 'utf8').slice(-3000)}`);
  await sleep(1000);
}

const flatSpecs = (suite) => [...(suite.specs ?? []), ...(suite.suites ?? []).flatMap(flatSpecs)];
const chosen = (recipe.projects ?? []).map((name) => `--project=${name}`);
const listed = JSON.parse(spawnSync('playwright', ['test', '--list', '--reporter=json', ...chosen], { cwd: folder, env, encoding: 'utf8', maxBuffer: 1 << 28 }).stdout);
const tests = listed.suites.flatMap(flatSpecs).map(({ title, file, line }) => ({ name: `${file}:${line} ${title}`, at: `${file}:${line}`, playwright: [], everytest: [] }));
console.log(`${tests.length} tests`);

async function play(test, tool, action) {
  for (let before = -1, same = 0; same < 3; await sleep(50)) {
    const now = statSync(seenFile).size;
    same = now === before ? same + 1 : 0;
    before = now;
  }
  writeFileSync(seenFile, '');
  for (const file of [report, plantLog]) rmSync(file, { force: true });
  const [command, ...args] = tool === 'playwright' ? ['playwright', 'test'] : [tool, 'check', '--no-session'];
  const { stdout, stderr } = spawnSync(command, [...args, test.at, ...chosen, '--retries=0', '--workers=1', '--reporter=json'], {
    cwd: folder, encoding: 'utf8', maxBuffer: 1 << 28, timeout: 90_000, killSignal: 'SIGINT',
    env: { ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: report, ...(action && { PLANTED: action, PLANT_LOG: plantLog }) },
  });
  for (let before = -1, same = 0; same < 4; await sleep(100)) {
    const now = statSync(seenFile).size;
    same = now === before ? same + 1 : 0;
    before = now;
  }
  const results = existsSync(report) ? JSON.parse(readFileSync(report, 'utf8')).suites.flatMap(flatSpecs).flatMap((spec) => spec.tests.map(({ status, results }) => (status === 'expected' ? 'passed' : status === 'skipped' ? 'skipped' : results.at(-1)?.status))) : [];
  return {
    verdict: results.length === 1 ? results[0] : `${results.length} results ${(stdout + stderr).slice(-500)}`,
    node: /Node goes on with a test file[^\n]*\n((?: {4}[^\n]*\n)+)/.exec(stdout + stderr)?.[1].trim().replace(/\s+/g, ' '),
    planted: existsSync(plantLog) ? readFileSync(plantLog, 'utf8').split('\n').filter(Boolean).length : 0,
    requests: readFileSync(seenFile, 'utf8').split('\n').filter(Boolean).map((line) => JSON.parse(line)).sort((one, other) => one.number - other.number),
  };
}

for (let round = 0; round < rounds; round++) {
  for (const test of tests) {
    for (const arm of round % 2 ? ['everytest', 'playwright'] : ['playwright', 'everytest']) {
      const result = await play(test, arm === 'playwright' ? arm : binary);
      test[arm].push(result);
      if (!['passed', 'skipped'].includes(result.verdict)) console.log(`WRONG ${arm} round ${round} ${test.name}: ${result.verdict}`);
      if (result.node && !round) console.log(`NODE ${test.name}: ${result.node}`);
    }
  }
}
const count = { same: 0, different: 0, skipped: 0, silent: 0, state: 0 };
for (const test of tests) {
  const theirs = test.playwright.map(({ requests }) => requests);
  const verdicts = `playwright ${test.playwright.map(({ verdict }) => verdict)} everytest ${test.everytest.map(({ verdict }) => verdict)}`;
  if ([...test.playwright, ...test.everytest].every(({ verdict }) => verdict === 'skipped')) {
    count.skipped++;
    console.log(`TEST skipped ${test.name}`);
    continue;
  }
  const found = test.everytest.map(({ requests }) => compare(theirs, requests));
  const isSame = found.every(({ problems }) => !problems.length) && [...test.playwright, ...test.everytest].every(({ verdict }) => verdict === 'passed');
  count[isSame ? 'same' : 'different']++;
  const [{ steady, unsteady, isOrdered }] = found;
  if (!steady) count.silent++;
  console.log(`TEST ${isSame ? 'same' : 'DIFFERENT'} ${test.name}: ${steady} requests${isOrdered ? ' in order' : ''}, ${unsteady} that differ between Playwright's own rounds; ${verdicts}`);
  if (found.some(({ states }) => states.length)) count.state++;
  found.forEach(({ problems, extras, states }, round) => {
    for (const state of states.slice(0, 2)) console.log(`  STATE round ${round}: ${state.slice(0, 2500)}`);
    for (const problem of problems.slice(0, 6)) console.log(`  round ${round}: ${problem.slice(0, 700)}`);
    for (const extra of extras.slice(0, 8)) console.log(`  EXTRA round ${round}: ${extra}`);
  });
}
console.log(`EFFECT the same in ${count.same} of ${tests.length} tests, ${count.different} different, ${count.skipped} skipped in both, ${count.silent} without a steady request, ${count.state} with a router state that Playwright never had; ${rounds} rounds each`);

for (const action of ACTIONS) {
  const seen = { used: 0, effect: 0, verdict: 0, neither: 0 };
  for (const test of tests) {
    const result = await play(test, planted, action);
    if (!result.planted) continue;
    seen.used++;
    const { problems, extras } = compare(test.playwright.map(({ requests }) => requests), result.requests);
    const isRed = result.verdict !== 'passed';
    if (problems.length) seen.effect++;
    if (isRed) seen.verdict++;
    if (!problems.length && !isRed) seen.neither++;
    console.log(`PLANT ${action} ${test.name}: left out ${result.planted}, ${result.verdict}, ${problems[0]?.slice(0, 300) ?? 'the same effect'}${extras.map((extra) => `; ${extra}`).join('').slice(0, 300)}`);
  }
  console.log(`PLANTED ${action}: used by ${seen.used} tests, another effect in ${seen.effect}, the test itself failed in ${seen.verdict}, noticed by neither in ${seen.neither}`);
}
spawnSync('fuser', ['-k', '3000/tcp']);
if (count.different) process.exitCode = 1;
