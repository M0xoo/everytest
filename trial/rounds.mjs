// usage: node rounds.mjs <recipe.json> <rounds> <name=binary|playwright>...: the whole suite with each of them in turns
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const [recipeFile, rounds, ...given] = process.argv.slice(2);
const recipe = JSON.parse(readFileSync(recipeFile, 'utf8'));
const checkout = resolve('project');
const folder = join(checkout, recipe.folder ?? '');
const results = resolve('results');
for (const place of [checkout, results]) mkdirSync(place, { recursive: true });
const env = { ...process.env, CI: '1', NO_COLOR: '1', FORCE_COLOR: '0', COREPACK_ENABLE_DOWNLOAD_PROMPT: '0', ...recipe.env };
const programs = [];
for (let at = folder; at.startsWith(checkout); at = dirname(at)) programs.push(join(at, 'node_modules/.bin'));
env.PATH = [...programs, env.PATH].join(':');
const run = (command, cwd) => {
  if (spawnSync('bash', ['-ec', command], { cwd, env, stdio: ['ignore', 'inherit', 'inherit'] }).status) throw new Error(`${command} failed`);
};
run(`git init -q . && git fetch -q --depth=1 https://github.com/${recipe.repo} ${recipe.commit} && git checkout -q FETCH_HEAD`, checkout);
for (const command of recipe.install) run(command, folder);
run('npx playwright install chromium', folder);
for (const { command, url } of recipe.start ?? []) {
  spawn('bash', ['-c', command], { cwd: folder, env, stdio: 'ignore', detached: true }).unref();
  while (!(await fetch(url).then((answer) => answer.ok, () => false))) await sleep(200);
}
const arms = given.map((one) => ({ name: one.split('=')[0], binary: one.split('=')[1], passed: 0, flaky: 0, failed: 0, resets: 0, reasons: {}, seconds: [] }));
const all = (suite) => [...(suite.specs ?? []), ...(suite.suites ?? []).flatMap(all)];
const start = Date.now();
for (let round = 0; round < Number(rounds) && Date.now() - start < 40 * 60_000; round++) {
  for (const arm of [...arms.slice(round % arms.length), ...arms.slice(0, round % arms.length)]) {
    const [command, ...before] = arm.binary === 'playwright' ? ['playwright', 'test'] : [resolve(arm.binary), 'check', '--no-session'];
    const file = `${results}/${arm.name}-${round}.json`;
    const args = [...before, ...(recipe.projects ?? []).map((project) => `--project=${project}`), '--retries=0', '--workers=1', '--reporter=json', ...(process.env.SHARD ? [`--shard=${process.env.SHARD}`] : [])];
    const began = Date.now();
    const { stdout, stderr, status } = spawnSync(command, args, { cwd: folder, encoding: 'utf8', maxBuffer: 1 << 30, timeout: 30 * 60_000, killSignal: 'SIGINT', env: { ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: file, EVERYTEST_TRIAL_IDLE: `${results}/idle-${arm.name}.txt` } });
    arm.seconds.push(((Date.now() - began) / 1000).toFixed(1));
    let report;
    try {
      report = JSON.parse(readFileSync(file, 'utf8'));
    } catch {
      writeFileSync(`${results}/${arm.name}-${round}.txt`, stdout + stderr);
      console.log(`${arm.name} round ${round}: no report, ended with ${status}\n${(stdout + stderr).slice(-2000)}`);
      continue;
    }
    for (const spec of all(report)) for (const test of spec.tests) {
      const last = test.results.at(-1);
      if (test.expectedStatus === 'skipped' || last?.status === 'skipped') continue;
      if (test.status === 'expected') { arm.passed++; continue; }
      arm.failed++;
      if (JSON.stringify(test.results).includes('CONNECTION_RESET')) arm.resets++;
      const why = `${spec.title.slice(0, 60)}: ${(last?.error?.message ?? last?.status ?? 'did not run').replace(/\x1b\[\d+m/g, '').split('\n').slice(0, 3).join(' | ').slice(0, 200)}`;
      arm.reasons[why] = (arm.reasons[why] ?? 0) + 1;
    }
    console.log(`round ${round} ${arm.name}: ${arm.passed} passed, ${arm.failed} failed so far, ${arm.seconds.at(-1)} s`);
  }
  const own = arms.find(({ binary }) => binary === 'playwright');
  const broken = round === 0 && own ? arms.filter(({ passed }) => passed < own.passed / 2) : [];
  if (broken.length) {
    console.log(`stopped after the first round: ${broken.map(({ name }) => name).join(' and ')} passed less than half of what Playwright passes`);
    break;
  }
}
const middle = (list) => [...list].map(Number).sort((a, b) => a - b)[Math.floor(list.length / 2)];
console.log('| | passed | failed | resets | median s | seconds of each round |\n|---|---|---|---|---|---|');
for (const { name, passed, failed, resets, seconds } of arms) console.log(`| ${name} | ${passed} | ${failed} | ${resets} | ${middle(seconds)} | ${seconds.join(', ')} |`);
for (const { name, reasons } of arms) for (const [why, count] of Object.entries(reasons)) console.log(`\n${name}, ${count} times: ${why}`);
for (const { name } of arms) if (existsSync(`${results}/idle-${name}.txt`)) {
  const waits = readFileSync(`${results}/idle-${name}.txt`, 'utf8').trim().split('\n').map((line) => line.split(' '));
  const times = waits.map(([time]) => Number(time)).sort((a, b) => a - b);
  const at = (share) => times[Math.min(times.length - 1, Math.floor(times.length * share))];
  console.log(`\n${name}: ${times.length} presses waited for an idle page, the time ran out ${waits.filter(([, ranOut]) => ranOut === 'true').length} times; ms median ${at(0.5)}, 90% ${at(0.9)}, 99% ${at(0.99)}, most ${at(1)}, all ${Math.round(times.reduce((a, b) => a + b, 0))}`);
}
process.exit();
