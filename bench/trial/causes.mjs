// What the time goes to when two or four workers run 1000 tests: one change at a time, in turns with Hurl.
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const builds = resolve(process.argv[2]), hurl = resolve(process.argv[3]);
const suites = resolve('bench/suites/api'), effects = resolve('fx'), log = join(effects, 'log'), ROUNDS = 20, COPIES = 125;
mkdirSync(effects, { recursive: true });
const env = { ...process.env, EFFECTS: effects, NO_COLOR: '1' };
delete env.CI;
delete env.GITHUB_ACTIONS;
for (const [folder, end] of [['playwright', '.spec.ts'], ['hurl', '.hurl']]) {
  cpSync(join(suites, folder), folder, { recursive: true });
  for (const file of readdirSync(folder).filter((file) => file.endsWith(end)))
    for (let i = 2; i <= COPIES; i++) writeFileSync(join(folder, file.replace(end, `-${i}${end}`)), readFileSync(join(folder, file)));
}
cpSync('playwright', 'by-file', { recursive: true });
const config = readFileSync('by-file/playwright.config.ts', 'utf8');
writeFileSync('by-file/playwright.config.ts', config.replace('fullyParallel: true', 'fullyParallel: false'));
if (config === readFileSync('by-file/playwright.config.ts', 'utf8')) throw new Error('the config was not changed');

const middle = (values) => { const sorted = values.toSorted((a, b) => a - b); return (sorted[(sorted.length - 1) >> 1] + sorted[sorted.length >> 1]) / 2; };
const check = (build, j) => [join(builds, build, 'everytest'), ['check', '--no-session', '-j', String(j)]];
const cases = [1, 2, 4].flatMap((j) => [
  ['branch', j, 'playwright', ...check('branch', j)],
  ['one thread for tokio', j, 'playwright', ...check('single', j)],
  ['mimalloc', j, 'playwright', ...check('mimalloc', j)],
  ['a file at a time', j, 'by-file', ...check('branch', j)],
  ['hurl', j, 'hurl', 'sh', ['-c', `exec ${hurl} --test --jobs ${j} *.hurl`]],
]);
const server = spawn('node', [join(suites, 'server.mjs')], { env, stdio: 'ignore' });
await new Promise((done) => setTimeout(done, 700));
const seen = new Map();
let asked, isBad = false;
for (let round = 0; round <= ROUNDS; round++) {
  const start = (round * 7) % cases.length;
  for (const [tool, j, cwd, program, args] of [...cases.slice(start), ...cases.slice(0, start)]) {
    await fetch('http://127.0.0.1:4311/forget');
    writeFileSync(log, '');
    const began = performance.now();
    const run = spawnSync('/usr/bin/time', ['-f', '%U %S %w %c', '-o', '/tmp/time', program, ...args], { cwd, env, stdio: 'ignore' });
    const wall = performance.now() - began;
    if (run.status) { isBad = true; console.log(`${tool} failed with ${j} at once`); continue; }
    const [user, system, waits, taken] = readFileSync('/tmp/time', 'utf8').trim().split(' ').map(Number);
    const did = readFileSync(log, 'utf8').split('\n').sort().join('\n');
    asked ??= did;
    if (asked !== did) { isBad = true; console.log(`${tool} did something else with ${j} at once`); }
    if (round) seen.set(`${tool} ${j}`, [...(seen.get(`${tool} ${j}`) ?? []), [wall, user * 1000, system * 1000, waits, taken]]);
  }
}
console.log('| 1000 tests | at once | wall ms | fastest | slowest | user ms | system ms | waits | taken off | of the branch | rounds faster than it |\n|---|---|---|---|---|---|---|---|---|---|---|');
for (const [tool, j] of cases) {
  const runs = seen.get(`${tool} ${j}`), branch = seen.get(`branch ${j}`), walls = runs.map(([wall]) => wall);
  const cells = [middle(walls), Math.min(...walls), Math.max(...walls), ...[1, 2, 3, 4].map((at) => middle(runs.map((run) => run[at])))].map((value) => value.toFixed(0));
  console.log(`| ${tool} | ${j} | ${cells.join(' | ')} | ${(middle(walls) / middle(branch.map(([wall]) => wall))).toFixed(3)} | ${walls.filter((wall, i) => wall < branch[i]?.[0]).length} |`);
}
for (const j of [1, 2]) {
  const [, , cwd, program, args] = cases.find(([tool, at]) => tool === 'branch' && at === j);
  spawnSync('perf', ['record', '-e', 'cpu-clock', '-F', '4999', '-g', '-o', `/tmp/perf-${j}`, program, ...args], { cwd, env, stdio: 'ignore' });
}
server.kill();
process.exitCode = isBad ? 1 : 0;
