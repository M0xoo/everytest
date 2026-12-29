// How much more workers bring, with a server on one thread and with one on many. usage: node workers.mjs <everytest> <the same, reading ahead> <hurl> <server>
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const [everytest, ahead, hurl, quick] = process.argv.slice(2).map((path) => resolve(path));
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
const middle = (values) => { const sorted = values.toSorted((a, b) => a - b); return (sorted[(sorted.length - 1) >> 1] + sorted[sorted.length >> 1]) / 2; };
const cases = [1, 2, 4].flatMap((j) => [
  ['everytest', j, 'playwright', everytest, ['check', '--no-session', '-j', String(j)]],
  ['ahead', j, 'playwright', ahead, ['check', '--no-session', '-j', String(j)]],
  ['hurl', j, 'hurl', 'sh', ['-c', `exec ${hurl} --test --jobs ${j} *.hurl`]],
]);
let isBad = false;
console.log('| 1000 tests, server | tool | at once | wall ms | fastest | slowest | processor of the tool ms | of the server ms | against 1 at once |\n|---|---|---|---|---|---|---|---|---|');
for (const [name, command] of [['Node, one thread', ['node', join(suites, 'server.mjs')]], ['Rust, a thread for each connection', [quick, log]]]) {
  writeFileSync(log, '');
  const server = spawn(command[0], command.slice(1), { env, stdio: 'inherit' });
  await new Promise((done) => setTimeout(done, 700));
  const ticks = () => { const f = readFileSync(`/proc/${server.pid}/stat`, 'utf8').split(') ')[1].split(' '); return (Number(f[11]) + Number(f[12])) * 10; };
  const seen = new Map();
  let asked;
  for (let round = 0; round <= ROUNDS; round++) for (const [tool, j, cwd, program, args] of round % 2 ? cases : cases.toReversed()) {
    await fetch('http://127.0.0.1:4311/forget');
    writeFileSync(log, '');
    const before = ticks(), began = performance.now();
    const run = spawnSync('/usr/bin/time', ['-f', '%U %S', '-o', '/tmp/time', program, ...args], { cwd, env, stdio: 'ignore' });
    const wall = performance.now() - began;
    if (run.status) throw new Error(`${tool} failed with ${j} at once`);
    const [user, system] = readFileSync('/tmp/time', 'utf8').trim().split(' ').map(Number);
    const did = readFileSync(log, 'utf8').split('\n').sort().join('\n');
    asked ??= did;
    if (asked !== did) { isBad = true; console.log(`${tool} did something else with ${j} at once`); }
    if (round) seen.set(`${tool} ${j}`, [...(seen.get(`${tool} ${j}`) ?? []), [wall, (user + system) * 1000, ticks() - before]]);
  }
  for (const [tool, j] of cases) {
    const of = (key, at) => seen.get(key).map((run) => run[at]);
    const walls = of(`${tool} ${j}`, 0);
    console.log(`| ${name} | ${tool} | ${j} | ${[middle(walls), Math.min(...walls), Math.max(...walls), middle(of(`${tool} ${j}`, 1)), middle(of(`${tool} ${j}`, 2))].map((value) => value.toFixed(0)).join(' | ')} | ${(middle(of(`${tool} 1`, 0)) / middle(walls)).toFixed(2)}x |`);
  }
  server.kill();
  await new Promise((done) => server.on('exit', done));
}
if (isBad) process.exit(1);
