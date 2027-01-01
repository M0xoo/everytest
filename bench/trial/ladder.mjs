// Builds along main, in turns: how much each is slower than the one before.
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const builds = resolve(process.argv[2]);
const suites = resolve('bench/suites/api'), effects = resolve('fx'), log = join(effects, 'log'), ROUNDS = 60, COPIES = 125;
mkdirSync(effects, { recursive: true });
const env = { ...process.env, EFFECTS: effects, NO_COLOR: '1' };
delete env.CI;
delete env.GITHUB_ACTIONS;
for (const copies of [1, 25, 125]) for (const [folder, end] of [['playwright', '.spec.ts'], ['hurl', '.hurl']]) {
  const at = `${folder}-${copies}`;
  cpSync(join(suites, folder), at, { recursive: true });
  for (const file of readdirSync(at).filter((file) => file.endsWith(end)))
    for (let i = 2; i <= copies; i++) writeFileSync(join(at, file.replace(end, `-${i}${end}`)), readFileSync(join(at, file)));
}
const middle = (values) => { const sorted = values.toSorted((a, b) => a - b); return (sorted[(sorted.length - 1) >> 1] + sorted[sorted.length >> 1]) / 2; };
/** Between which values the true median is, in 99 of 100 cases, as in bench/gate.mjs. */
function between(ratios) {
  let state = 1;
  const random = () => (state = (state * 48271) % 2147483647) / 2147483647;
  const medians = Array.from({ length: 4000 }, () => middle(ratios.map(() => ratios[Math.floor(random() * ratios.length)]))).sort((a, b) => a - b);
  return [medians[19], medians[3980]];
}
const STEPS = readdirSync(builds).sort();
const ROWS = [['1 test', 1, 0], ['8 tests, 4 at once', 1, 4], ['200 tests, 1 at once', 25, 1], ['1000 tests, 4 at once', 125, 4]];
const cases = ROWS.flatMap(([row, copies, j]) => STEPS.map((step) => [step, row, `playwright-${copies}`, join(builds, step, 'everytest'), ['check', '--no-session', ...(step.endsWith('not-kept') ? ['--record', 'false'] : []), ...(j ? ['-j', String(j)] : ['-g', 'answers in JSON'])]]));
const server = spawn('node', [join(suites, 'server.mjs')], { env, stdio: 'ignore' });
await new Promise((done) => setTimeout(done, 700));
const seen = new Map();
const asked = {};
let isBad = false;
for (let round = 0; round <= ROUNDS; round++) {
  const start = (round * 5) % cases.length, turn = [...cases.slice(start), ...cases.slice(0, start)];
  for (const [tool, j, cwd, program, args] of round % 2 ? turn.reverse() : turn) {
    await fetch('http://127.0.0.1:4311/forget');
    writeFileSync(log, '');
    const began = performance.now();
    const run = spawnSync('/usr/bin/time', ['-f', '%U %S %w %M', '-o', '/tmp/time', program, ...args], { cwd, env: tool.endsWith('no-git') ? { ...env, PATH: effects } : env, stdio: 'ignore' });
    const wall = performance.now() - began;
    if (run.status) { isBad = true; console.log(`${tool} failed in ${j}`); continue; }
    const [user, system, waits, memory] = readFileSync('/tmp/time', 'utf8').trim().split(' ').map(Number);
    const did = readFileSync(log, 'utf8').split('\n').sort().join('\n');
    asked[j] ??= did;
    if (asked[j] !== did) { isBad = true; console.log(`${tool} did something else in ${j}`); }
    if (round) seen.set(`${tool} ${j}`, [...(seen.get(`${tool} ${j}`) ?? []), [wall, user * 1000, system * 1000, waits, memory]]);
  }
}
console.log('| | build | wall ms | user ms | system ms | memory KB | of the first | of the one before | 99 % |\n|---|---|---|---|---|---|---|---|---|');
for (const [step, row] of cases) {
  const of = (name) => seen.get(`${name} ${row}`), runs = of(step), first = of(STEPS[0]), before = of(STEPS[STEPS.indexOf(step) - 1]);
  const over = (others) => runs.map(([wall], i) => wall / others[i][0]);
  const cells = [0, 1, 2, 4].map((at) => middle(runs.map((run) => run[at])).toFixed(at ? 0 : 1));
  console.log(`| ${row} | ${step} | ${cells.join(' | ')} | ${middle(over(first)).toFixed(3)} | ${before ? `${middle(over(before)).toFixed(3)} | ${between(over(before)).map((value) => value.toFixed(3)).join(' to ')}` : ' | '} |`);
}
server.kill();
process.exitCode = isBad ? 1 : 0;
