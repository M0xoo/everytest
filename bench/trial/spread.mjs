// Where a slow run of 8 tests at 4 at once comes from, and what 1000 tests gain in separate processes, which share only the machine and the server.
// usage: node spread.mjs <everytest> <the same, reading ahead> <hurl> <server>
import { spawn, spawnSync } from 'node:child_process';
import { closeSync, cpSync, mkdirSync, openSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const [everytest, ahead, hurl, quick] = process.argv.slice(2).map((path) => resolve(path));
const suites = resolve('bench/suites/api'), effects = resolve('fx'), log = join(effects, 'log'), COPIES = 128, ROUNDS = Number(process.env.ROUNDS ?? 20), SMALL = 20 * ROUNDS, isLinux = process.platform === 'linux';
// What a run says, in memory: kept to know why one failed
const SAID = isLinux ? '/dev/shm/said' : '/tmp/said';
mkdirSync(effects, { recursive: true });
const env = { ...process.env, EFFECTS: effects, NO_COLOR: '1' };
delete env.CI;
delete env.GITHUB_ACTIONS;
const at = (values, share) => values.toSorted((a, b) => a - b)[Math.min(values.length - 1, Math.floor(values.length * share))];
const middle = (values) => (at(values, 0.5) + at(values, (values.length / 2 - 1) / values.length)) / 2;

for (const [folder, end] of [['playwright', '.spec.ts'], ['hurl', '.hurl']]) {
  const files = readdirSync(join(suites, folder)).filter((file) => file.endsWith(end));
  cpSync(join(suites, folder), `${folder}-small`, { recursive: true });
  for (const [name, isMine] of [['whole', () => true], ...[0, 1, 2, 3].map((part) => [`part${part}`, (i) => i % 4 === part])]) {
    const into = `${folder}-${name}`;
    cpSync(join(suites, folder), into, { recursive: true, filter: (from) => !from.endsWith(end) });
    for (const file of files) for (let i = 0; i < COPIES; i++) if (isMine(i)) writeFileSync(join(into, file.replace(end, `-${i}${end}`)), readFileSync(join(suites, folder, file)));
  }
}
const start = async (command) => {
  writeFileSync(log, '');
  const server = spawn(command[0], command.slice(1), { env, stdio: ['ignore', 'ignore', 'inherit'] }), end = () => server.kill();
  process.on('exit', end);
  await new Promise((done) => setTimeout(done, 700));
  return async () => { process.off('exit', end); server.kill(); await new Promise((done) => server.on('exit', done)); };
};
const node = ['node', join(suites, 'server.mjs')];
const ours = (program, j) => [program, 'check', '--no-session', '-j', String(j)];
const theirs = (j) => ['sh', '-c', `exec ${hurl} --test --jobs ${j} *.hurl`];
const forget = async () => { await fetch('http://127.0.0.1:4311/forget'); writeFileSync(log, ''); };

let stop = await start(node);
const stolen = () => isLinux && Number(readFileSync('/proc/stat', 'utf8').split('\n')[0].trim().split(/\s+/)[8]) * 10;
const runs = { everytest: [], hurl: [] }, broken = [];
for (let round = 0; round <= SMALL; round++) for (const tool of round % 2 ? ['everytest', 'hurl'] : ['hurl', 'everytest']) {
  await forget();
  const before = stolen(), began = performance.now();
  const [program, ...args] = [...(isLinux ? ['/usr/bin/time', '-f', '%w %c %F', '-o', '/tmp/time'] : []), ...(tool === 'hurl' ? theirs(4) : ours(everytest, 4))];
  const out = openSync(SAID, 'w');
  const { status } = spawnSync(program, args, { cwd: tool === 'hurl' ? 'hurl-small' : 'playwright-small', env, stdio: ['ignore', out, out] });
  const wall = performance.now() - began;
  closeSync(out);
  if (status !== 0) { broken.push({ tool, round, status, said: readFileSync(SAID, 'utf8') }); continue; }
  if (round) runs[tool].push({ round, wall, stolen: stolen() - before, said: isLinux ? readFileSync('/tmp/time', 'utf8').trim() : '' });
}
console.log(`| 8 tests, 4 at once, ${SMALL} runs | fastest | median | 95 % | 99 % | slowest | over 1.5 times the median | failed |\n|---|---|---|---|---|---|---|---|`);
for (const [tool, all] of Object.entries(runs)) {
  const walls = all.map(({ wall }) => wall);
  console.log(`| ${tool} | ${[0, 0.5, 0.95, 0.99, 1].map((share) => at(walls, share).toFixed(1)).join(' | ')} | ${walls.filter((wall) => wall > 1.5 * middle(walls)).length} | ${broken.filter((run) => run.tool === tool).length} |`);
}
for (const { tool, round, status, said } of broken.slice(0, 5)) console.log(`\n${tool} failed in round ${round} with ${status} and said:\n${said}`);
for (const [tool, all] of Object.entries(runs)) {
  console.log(`\nThe slowest of ${tool}, then three in the middle: round, ms, ms stolen from the machine, waits, switches forced on it, pages read from disk`);
  const sorted = all.toSorted((a, b) => b.wall - a.wall);
  for (const { round, wall, stolen, said } of [...sorted.slice(0, 8), ...sorted.slice(sorted.length >> 1, (sorted.length >> 1) + 3)]) console.log(`${round}  ${wall.toFixed(1)}  ${stolen}  ${said}`);
}

const traced = [];
for (let round = 0; isLinux && round < 300; round++) {
  await forget();
  const file = `/tmp/calls-${round}`, began = performance.now();
  spawnSync('strace', ['-f', '-ttt', '-T', '-o', file, ...ours(everytest, 4)], { cwd: 'playwright-small', env, stdio: 'ignore' });
  traced.push({ file, wall: performance.now() - began });
}
traced.sort((a, b) => b.wall - a.wall);
if (isLinux) console.log(`\nUnder strace, 300 runs: median ${middle(traced.map(({ wall }) => wall)).toFixed(1)}, slowest ${traced.slice(0, 5).map(({ wall }) => wall.toFixed(1)).join(', ')} ms`);
for (const { file, wall } of isLinux ? [...traced.slice(0, 3), traced[150]] : []) {
  const lines = readFileSync(file, 'utf8').split('\n'), first = Number(lines[0].split(/\s+/)[1]);
  console.log(`\n== ${wall.toFixed(1)} ms: calls of 4 ms and more (thread, began at ms, call, took s)`);
  for (const line of lines) {
    const took = Number(line.match(/<(\d+\.\d+)>$/)?.[1] ?? 0);
    if (took < 0.004) continue;
    const [thread, time, ...rest] = line.split(/\s+/);
    console.log(`${thread} ${((Number(time) - first) * 1000).toFixed(1)} ${rest.join(' ').slice(0, 150)} <${took}>`);
  }
}
await stop();

const cases = [
  ['everytest', '1 process, 1 at once', 'playwright', false, ours(everytest, 1)], ['everytest', '1 process, 4 at once', 'playwright', false, ours(everytest, 4)], ['everytest', '4 processes, 1 at once each', 'playwright', true, ours(everytest, 1)],
  ['ahead', '1 process, 4 at once', 'playwright', false, ours(ahead, 4)],
  ['hurl', '1 process, 1 at once', 'hurl', false, theirs(1)], ['hurl', '1 process, 4 at once', 'hurl', false, theirs(4)], ['hurl', '4 processes, 1 at once each', 'hurl', true, theirs(1)],
];
console.log(`\n| ${COPIES * 8} tests, server | tool | how | wall ms | fastest | slowest | against 1 at once | failed |\n|---|---|---|---|---|---|---|---|`);
let isBad = false;
for (const [name, command] of [['Node, one thread', node], ['Rust, a thread for each connection', [quick, log]]]) {
  stop = await start(command);
  const seen = cases.map(() => []), failed = cases.map(() => 0);
  let asked;
  for (let round = 0; round <= ROUNDS; round++) for (const index of round % 2 ? cases.keys() : [...cases.keys()].toReversed()) {
    const [tool, how, folder, isSplit, [program, ...args]] = cases[index];
    await forget();
    const out = openSync(SAID, 'w'), began = performance.now();
    const codes = await Promise.all((isSplit ? [0, 1, 2, 3].map((part) => `part${part}`) : ['whole']).map((part) =>
      new Promise((done) => spawn(program, args, { cwd: `${folder}-${part}`, env, stdio: ['ignore', out, out] }).on('exit', done))));
    const wall = performance.now() - began;
    closeSync(out);
    if (codes.some((code) => code !== 0)) { failed[index]++; console.log(`\n${tool}, ${how}, failed in round ${round} with ${codes} and said:\n${readFileSync(SAID, 'utf8').slice(-1500)}`); continue; }
    const did = readFileSync(log, 'utf8').split('\n').sort().join('\n');
    asked ??= did;
    if (asked !== did) { isBad = true; console.log(`${tool}, ${how}, did something else`); }
    if (round) seen[index][round - 1] = wall;
  }
  for (const [index, [tool, how]] of cases.entries()) {
    const walls = seen[index].filter(Boolean);
    if (!walls.length) continue;
    const alone = seen[cases.findIndex((other) => other[0] === (tool === 'ahead' ? 'everytest' : tool))].filter(Boolean);
    console.log(`| ${name} | ${tool} | ${how} | ${[middle(walls), Math.min(...walls), Math.max(...walls)].map((value) => value.toFixed(0)).join(' | ')} | ${(middle(alone) / middle(walls)).toFixed(2)}x | ${failed[index]} |`);
  }
  const ratios = seen[1].map((wall, round) => seen[3][round] / wall).filter(Boolean);
  console.log(`| ${name} | ahead | against without, round by round | ${middle(ratios).toFixed(3)} | ${Math.min(...ratios).toFixed(3)} | ${Math.max(...ratios).toFixed(3)} | faster in ${ratios.filter((ratio) => ratio < 1).length} of ${ratios.length} | |`);
  await stop();
}
if (isBad) process.exit(1);
