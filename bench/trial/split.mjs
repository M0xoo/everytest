// Where the time of a run goes: before the first request, while the server works, after the last answer.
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
const STEPS = readdirSync(builds).sort();
const ROWS = [['1 test', 1, 0], ['8 tests, 4 at once', 1, 4], ['200 tests, 1 at once', 25, 1], ['200 tests, 4 at once', 25, 4], ['1000 tests, 1 at once', 125, 1], ['1000 tests, 2 at once', 125, 2], ['1000 tests, 4 at once', 125, 4]];
const cases = ROWS.flatMap(([row, copies, j]) => [
  ...STEPS.map((step) => [step, row, `playwright-${copies}`, join(builds, step, 'everytest'), ['check', '--no-session', ...(j ? ['-j', String(j)] : ['-g', 'answers in JSON'])]]),
  j ? ['hurl', row, `hurl-${copies}`, 'sh', ['-c', `exec ${hurl} --test --jobs ${j} *.hurl`]] : ['hurl', row, `hurl-${copies}`, hurl, ['--test', 'answers-in-json.hurl']],
]);
const server = spawn('node', ['--import', resolve('bench/trial/busy.mjs'), join(suites, 'server.mjs')], { env, stdio: ['ignore', 'ignore', 'inherit', 'ipc'] });
await new Promise((done) => setTimeout(done, 700));
const ask = (word) => new Promise((done) => { server.once('message', done); server.send(word); });
const now = () => Number(process.hrtime.bigint()) / 1e6;
const seen = new Map();
let isBad = false;
for (let round = 0; round <= ROUNDS; round++) {
  const start = (round * 5) % cases.length, turn = [...cases.slice(start), ...cases.slice(0, start)];
  for (const [tool, row, cwd, program, args] of round % 2 ? turn.reverse() : turn) {
    await fetch('http://127.0.0.1:4311/forget');
    writeFileSync(log, '');
    await ask('reset');
    const began = now();
    const run = spawnSync(program, args, { cwd, env, stdio: 'ignore' });
    const ended = now();
    const { first, last, connections, requests, busy, cpu } = await ask('tell');
    if (run.status) { isBad = true; console.log(`${tool} failed in ${row}`); continue; }
    const values = [ended - began, first - began, last - first, ended - last, busy, cpu, requests, connections];
    if (round) seen.set(`${tool} ${row}`, [...(seen.get(`${tool} ${row}`) ?? []), values]);
  }
}
console.log('Medians of 40 rounds, ms.\n\n| | tool | whole run | before the first request | first request to last answer | after the last answer | server busy in between | server processor time | requests | connections | whole run, of Hurl, 99 % | in between, of Hurl, 99 % | whole run, of the build before, 99 % | before the first request, of the build before, 99 % | whole run, of the first build, 99 % |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|');
for (const [tool, row] of cases) {
  const runs = seen.get(`${tool} ${row}`), theirs = seen.get(`hurl ${row}`);
  const against = (at, others = theirs) => tool === 'hurl' || !others ? '' : between(runs.map((run, i) => run[at] / others[i][at])).map((value) => value.toFixed(3)).join('-');
  const older = seen.get(`${STEPS[STEPS.indexOf(tool) - 1]} ${row}`), oldest = tool === STEPS[0] ? undefined : seen.get(`${STEPS[0]} ${row}`);
  console.log(`| ${row} | ${tool} | ${runs[0].map((_, at) => middle(runs.map((run) => run[at])).toFixed(at < 6 ? 1 : 0)).join(' | ')} | ${against(0)} | ${against(2)} | ${against(0, older)} | ${against(1, older)} | ${against(0, oldest)} |`);
}
writeFileSync('free.json', JSON.stringify(Object.fromEntries(seen)));
// A test that expects something wrong has to fail in both.
for (const [tool, folder, file, right, wrong, program, args] of [
  ...STEPS.map((step) => [step, 'playwright-1', 'todos.spec.ts', 'done: true }); // changed', 'done: false }); // changed', join(builds, step, 'everytest'), ['check', '--no-session']]),
  ['hurl', 'hurl-1', 'changes-a-todo.hurl', 'jsonpath "$.done" == true', 'jsonpath "$.done" == false', 'sh', ['-c', `exec ${hurl} --test *.hurl`]],
]) {
  const text = readFileSync(join(folder, file), 'utf8');
  if (!text.includes(right)) throw new Error(`${file} has no ${right}`);
  writeFileSync(join(folder, file), text.replace(right, wrong));
  await fetch('http://127.0.0.1:4311/forget');
  const { status } = spawnSync(program, args, { cwd: folder, env, stdio: 'ignore' });
  writeFileSync(join(folder, file), text);
  console.log(`${tool} with a planted fault ends with ${status}`);
  if (!status) isBad = true;
}
server.kill();
process.exitCode = isBad ? 1 : 0;
