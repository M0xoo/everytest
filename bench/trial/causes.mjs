// Seven rows, one change next to what it builds on, in turns with Hurl.
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const builds = resolve(process.argv[2]), hurl = resolve(process.argv[3]);
const suites = resolve('bench/suites/api'), effects = resolve('fx'), log = join(effects, 'log'), ROUNDS = 40, COPIES = 125;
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
const STEPS = ['next-test', 'per-test'];
const ROWS = [['1 test', 1, 0], ['8 tests, 4 at once', 1, 4], ['200 tests, 1 at once', 25, 1], ['200 tests, 4 at once', 25, 4], ['1000 tests, 1 at once', 125, 1], ['1000 tests, 2 at once', 125, 2], ['1000 tests, 4 at once', 125, 4]];
const cases = ROWS.flatMap(([row, copies, j]) => [
  ...STEPS.map((step) => [step, row, `playwright-${copies}`, join(builds, step, 'everytest'), ['check', '--no-session', ...(j ? ['-j', String(j)] : ['-g', 'answers in JSON'])]]),
  j ? ['hurl', row, `hurl-${copies}`, 'sh', ['-c', `exec ${hurl} --test --jobs ${j} *.hurl`]] : ['hurl', row, `hurl-${copies}`, hurl, ['--test', 'answers-in-json.hurl']],
]);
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
    const run = spawnSync('/usr/bin/time', ['-f', '%U %S %w %M', '-o', '/tmp/time', program, ...args], { cwd, env, stdio: 'ignore' });
    const wall = performance.now() - began;
    if (run.status) { isBad = true; console.log(`${tool} failed in ${j}`); continue; }
    const [user, system, waits, memory] = readFileSync('/tmp/time', 'utf8').trim().split(' ').map(Number);
    const did = readFileSync(log, 'utf8').split('\n').sort().join('\n');
    asked[j] ??= did;
    if (asked[j] !== did) { isBad = true; console.log(`${tool} did something else in ${j}`); }
    if (round) seen.set(`${tool} ${j}`, [...(seen.get(`${tool} ${j}`) ?? []), [wall, user * 1000, system * 1000, waits, memory]]);
  }
}
console.log('| | tool | wall ms | fastest | slowest | user ms | system ms | waits | memory KB | of the step before | rounds faster than it | of Hurl | | each round against Hurl, 99 % | rounds faster than Hurl |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|');
for (const [tool, row] of cases) {
  const runs = seen.get(`${tool} ${row}`), walls = runs.map(([wall]) => wall), theirs = seen.get(`hurl ${row}`).map(([wall]) => wall);
  const before = seen.get(`${STEPS[STEPS.indexOf(tool) - 1]} ${row}`)?.map(([wall]) => wall);
  const cells = [middle(walls), Math.min(...walls), Math.max(...walls), ...[1, 2, 3, 4].map((at) => middle(runs.map((run) => run[at])))].map((value, i) => value.toFixed(i < 3 ? 1 : 0));
  const within = (value, all) => value >= Math.min(...all) && value <= Math.max(...all);
  const pairs = walls.map((wall, i) => wall / theirs[i]);
  const verdict = tool === 'hurl' ? '' : within(middle(walls), theirs) || within(middle(theirs), walls) ? 'not clear' : middle(walls) < middle(theirs) ? Math.max(...walls) < Math.min(...theirs) ? 'faster, apart' : 'faster' : 'LOSS';
  console.log(`| ${row} | ${tool} | ${cells.join(' | ')} | ${before ? (middle(walls) / middle(before)).toFixed(3) : ''} | ${before ? walls.filter((wall, i) => wall < before[i]).length : ''} | ${(middle(walls) / middle(theirs)).toFixed(2)} | ${verdict} | ${tool === 'hurl' ? ' | ' : `${between(pairs).map((value) => value.toFixed(2)).join('-')} | ${pairs.filter((pair) => pair < 1).length} of ${pairs.length}`} |`);
}
const [, , cwd, , args] = cases.find(([tool, row]) => tool === 'per-test' && row === '1000 tests, 1 at once');
const program = join(builds, 'frames', 'everytest');
spawnSync('perf', ['record', '-e', 'cpu-clock', '-F', '4999', '--call-graph', 'fp', '-o', '/tmp/perf', program, ...args], { cwd, env, stdio: 'ignore' });
spawnSync('strace', ['-f', '-c', '-S', 'calls', '-o', '/tmp/calls', program, ...args], { cwd, env, stdio: 'ignore' });
const [, , , , theirs] = cases.find(([tool, row]) => tool === 'hurl' && row === '1000 tests, 1 at once');
spawnSync('strace', ['-f', '-c', '-S', 'calls', '-o', '/tmp/calls-hurl', 'sh', ...theirs], { cwd: 'hurl-125', env, stdio: 'ignore' });
server.kill();
process.exitCode = isBad ? 1 : 0;
