// What each test of epic-stack leaves behind, seen from outside: the changes in its database, its mails, its uploads and the requests that change something.
// node run.mjs <rounds> <everytest> [everytest with planted actions that do nothing]
import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { Journal } from './journal.mjs';
import { counted, differences, pattern } from './judge.mjs';

const ACTIONS = ['click', 'fill', 'check', 'setInputFiles'];
const [rounds, binary, planted] = [Number(process.argv[2]), resolve(process.argv[3]), process.argv[4] && resolve(process.argv[4])];
const here = import.meta.dirname;
const recipe = JSON.parse(readFileSync(join(here, '../projects/epic-stack.json'), 'utf8'));
const folder = resolve('project');
const [seenFile, report, plantLog, serverLog] = ['seen.jsonl', 'report.json', 'plant.log', 'server.log'].map((name) => resolve(name));
const { CI, GITHUB_ACTIONS, ...env } = process.env;
mkdirSync(folder, { recursive: true });
env.PATH = `${folder}/node_modules/.bin:${env.PATH}`;
const run = (command) => {
  if (spawnSync('bash', ['-ec', command], { cwd: folder, env: { ...env, CI: '1' }, stdio: ['ignore', 'inherit', 'inherit'] }).status) throw new Error(`${command} failed`);
};
run(`git init -q . && git fetch -q --depth=1 https://github.com/${recipe.repo} ${recipe.commit} && git checkout -q FETCH_HEAD`);
for (const command of [...recipe.install, 'npx playwright install --with-deps chromium']) run(command);

const journal = new Journal(join(folder, 'prisma/data.db'));
const [emails, uploads] = ['email', 'uploaded'].map((name) => join(folder, 'tests/fixtures', name));
const filesIn = (path) => (existsSync(path) ? readdirSync(path, { recursive: true }).filter((name) => statSync(join(path, name)).isFile()) : []);
const [ownEmails, ownUploads] = [emails, uploads].map((path) => new Set(filesIn(path)));
const fresh = (path, own) => filesIn(path).filter((name) => !own.has(name));

writeFileSync(seenFile, '');
spawn('bash', ['-c', `exec npm run start:mocks > ${serverLog} 2>&1`], {
  cwd: folder,
  detached: true,
  stdio: 'ignore',
  // The project lifts its limit of logins per minute where this address is set, as its own tests need it.
  env: { ...env, PORT: '3000', SEEN_FILE: seenFile, NODE_OPTIONS: `--require ${join(here, 'server.cjs')}`, PLAYWRIGHT_TEST_BASE_URL: 'http://localhost:3000/' },
}).unref();
for (let tries = 0; !(await fetch('http://localhost:3000/').then(({ ok }) => ok, () => false)); tries++) {
  if (tries > 60) throw new Error(`the project's server does not answer\n${readFileSync(serverLog, 'utf8').slice(-3000)}`);
  await sleep(1000);
}

const flatSpecs = (suite) => [...(suite.specs ?? []), ...(suite.suites ?? []).flatMap(flatSpecs)];
const listed = JSON.parse(spawnSync('playwright', ['test', '--list', '--reporter=json'], { cwd: folder, env, encoding: 'utf8', maxBuffer: 1 << 28 }).stdout);
const tests = listed.suites.flatMap(flatSpecs).map(({ title, file, line }) => ({ name: `${file} > ${title}`, at: `${file}:${line}`, playwright: [], everytest: [] })).filter(({ name }) => name.includes(process.env.ONLY ?? ''));
console.log(`${tests.length} tests, tables ${journal.tables.join(' ')}, filled by the project itself: ${journal.own.join(' ')}`);

const clean = () => {
  journal.clean();
  for (const [path, own] of [[emails, ownEmails], [uploads, ownUploads]]) for (const name of fresh(path, own)) rmSync(join(path, name));
  writeFileSync(seenFile, '');
  rmSync(plantLog, { force: true });
  rmSync(report, { force: true });
};
async function settled() {
  for (let before = -1, same = 0; same < 4; await sleep(100)) {
    const now = journal.last() + statSync(seenFile).size;
    same = now === before ? same + 1 : 0;
    before = now;
  }
}
async function play(test, tool, action) {
  clean();
  const from = journal.last();
  const command = tool === 'playwright' ? ['playwright', 'test'] : [tool, 'check', '--no-session'];
  const began = Date.now();
  const { stdout, stderr } = spawnSync(command[0], [...command.slice(1), test.at, '--retries=0', '--workers=1', '--reporter=json'], {
    cwd: folder,
    encoding: 'utf8',
    maxBuffer: 1 << 28,
    timeout: 90_000,
    killSignal: 'SIGINT',
    env: { ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: report, NODE_OPTIONS: `--require ${join(here, 'seed.cjs')}`, ...(action && { PLANTED: action, PLANT_LOG: plantLog }) },
  });
  await settled();
  const results = existsSync(report) ? JSON.parse(readFileSync(report, 'utf8')).suites.flatMap(flatSpecs).flatMap((spec) => spec.tests.map(({ results }) => results.at(-1))) : [];
  const seen = readFileSync(seenFile, 'utf8').split('\n').filter(Boolean).map((line) => JSON.parse(line));
  const mails = seen.flatMap(({ mail }) => mail ?? []);
  if (fresh(emails, ownEmails).length > mails.length) throw new Error('a mail was kept that the recorder did not see');
  const uploaded = fresh(uploads, ownUploads)
    .map((name) => ({ name, at: statSync(join(uploads, name)).mtimeMs }))
    .sort((one, other) => one.at - other.at)
    .map(({ name }) => ({ name, sha256: createHash('sha256').update(readFileSync(join(uploads, name))).digest('hex') }));
  return {
    verdict: results.length === 1 ? results[0].status : `${results.length} results`,
    said: (results[0]?.errors?.map(({ message }) => message).join(' || ') || (results.length === 1 ? '' : (stdout + stderr).slice(-800))).replace(/\x1b\[\d+m/g, '').replace(/\s+/g, ' ').slice(0, 500),
    node: /Node goes on with a test file[^\n]*\n((?: {4}[^\n]*\n)+)/.exec(stdout + stderr)?.[1].trim().replace(/\s+/g, ' '),
    planted: existsSync(plantLog) ? readFileSync(plantLog, 'utf8').split('\n').filter(Boolean).length : 0,
    record: { began, changes: journal.since(from), rows: journal.rows(), mails, uploaded, requests: seen.flatMap(({ request }) => request ?? []) },
  };
}

for (let round = 0; round < rounds; round++) {
  for (const test of tests) {
    for (const arm of round % 2 ? ['everytest', 'playwright'] : ['playwright', 'everytest']) {
      const result = await play(test, arm === 'playwright' ? arm : binary);
      test[arm].push(result);
      if (result.verdict !== 'passed') console.log(`WRONG ${arm} round ${round} ${test.name}: ${result.verdict} ${result.said}`);
      if (result.node && !round) console.log(`NODE ${test.name}: ${result.node}`);
    }
  }
}
let same = 0;
for (const test of tests) {
  // A round that failed stopped half-way: with more than three rounds the effect is compared among those that passed, and the failures are counted.
  const passed = (arm) => (rounds > 3 ? test[arm].filter(({ verdict }) => verdict === 'passed') : test[arm]);
  const compared = { playwright: passed('playwright'), everytest: passed('everytest') };
  if (compared.playwright.length < 3 || !compared.everytest.length) {
    test.pattern = { problem: 'too few rounds passed' };
    console.log(`TEST not judged ${test.name}: passed in ${compared.playwright.length} of ${rounds} rounds of Playwright, ${compared.everytest.length} of EveryTest`);
    continue;
  }
  console.log(`PASSED ${test.name}: ${compared.playwright.length} of ${rounds} rounds of Playwright, ${compared.everytest.length} of EveryTest`);
  test.pattern = pattern(compared.playwright.map(({ record }) => record));
  const { changes, mails, uploaded, requests } = compared.playwright[0].record;
  const left = `${changes.length} changes, ${mails.length} mails, ${uploaded.length} uploads, ${requests.length} requests`;
  const verdicts = `playwright ${test.playwright.map(({ verdict }) => verdict)} everytest ${test.everytest.map(({ verdict }) => verdict)}`;
  if (test.pattern.problem) {
    console.log(`TEST unsteady ${test.name}: ${left}; ${verdicts}; ${test.pattern.problem}`);
    continue;
  }
  const found = compared.everytest.flatMap(({ record }, round) => differences(test.pattern, record).map((text) => `round ${round}: ${text}`));
  const isSame = !found.length && Object.values(compared).flat().every(({ verdict }) => verdict === 'passed');
  if (isSame) same++;
  const { same: toTheLetter, madeUp } = counted(test.pattern);
  console.log(`TEST ${isSame ? 'same' : 'DIFFERENT'} ${test.name}: ${left}; ${toTheLetter} values to the letter, ${madeUp} by identity; ${verdicts}`);
  for (const text of found) console.log(`  ${text}`);
}
console.log(`EFFECT the same in ${same} of ${tests.length} tests, ${rounds} rounds each`);

for (const action of planted ? ACTIONS : []) {
  const count = { used: 0, effect: 0, verdict: 0, neither: 0 };
  for (const test of tests.filter((test) => !test.pattern.problem)) {
    const result = await play(test, planted, action);
    if (!result.planted) continue;
    count.used++;
    const [first] = differences(test.pattern, result.record);
    const isRed = result.verdict !== 'passed';
    if (first) count.effect++;
    if (isRed) count.verdict++;
    if (!first && !isRed) count.neither++;
    console.log(`PLANT ${action} ${test.name}: left out ${result.planted}, ${result.verdict}, ${first ?? 'the same effect'}`);
  }
  console.log(`PLANTED ${action}: used by ${count.used} tests, another effect in ${count.effect}, the test itself failed in ${count.verdict}, noticed by neither in ${count.neither}`);
}
spawnSync('fuser', ['-k', '3000/tcp']);
if (same < tests.length) process.exitCode = 1;
