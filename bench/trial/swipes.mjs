// Trial only: three ways to scroll, in turns. Decided before the run: 40 rounds, none left out; a way is faster when
// the 99 % range of the middle ratio to the way before it lies under 1, with as many touches.
import { spawnSync } from 'node:child_process';
import { cpus } from 'node:os';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const binary = resolve(process.argv[2]), cwd = 'bench/suites/android/everytest', ROUNDS = 40;
const middle = (values) => { const all = values.toSorted((a, b) => a - b), half = all.length >> 1; return all.length % 2 ? all[half] : (all[half - 1] + all[half]) / 2; };
function between(ratios) { // as in bench/gate.mjs
  let state = 1;
  const random = () => (state = (state * 48271) % 2147483647) / 2147483647;
  const medians = Array.from({ length: 4000 }, () => middle(ratios.map(() => ratios[Math.floor(random() * ratios.length)])));
  medians.sort((a, b) => a - b);
  return [medians[19], medians[3980]];
}
console.log(cpus()[0].model);
for (const name of ['window_animation_scale', 'transition_animation_scale', 'animator_duration_scale']) spawnSync('adb', ['shell', `settings put global ${name} 0`]);
const WAYS = { 'two looks': { LOOKS_TWICE: '1' }, 'one look': {}, 'one look, quick': { QUICK: '1' } }, names = Object.keys(WAYS);
const seen = Object.fromEntries(names.map((name) => [name, []])), touches = Object.fromEntries(names.map((name) => [name, []]));
for (let round = -1; round < ROUNDS; round++) { // the first is a warm-up
  for (let turn = 0; turn < names.length; turn++) {
    const name = names[(((round + 3) % 3) + (round % 2 ? turn : names.length - turn)) % 3];
    const env = { ...process.env, NO_COLOR: '1', ...WAYS[name] };
    for (const other of ['CI', 'GITHUB_ACTIONS']) delete env[other];
    writeFileSync('/tmp/asked.txt', '');
    const { stdout, stderr, status } = spawnSync(binary, ['check', '--no-session', '-g', 'scrolls'], { cwd, env, encoding: 'utf8' });
    if (status) { console.log(name, 'FAILED', (stdout + stderr).slice(-1500)); process.exit(1); }
    const step = JSON.parse(readFileSync(`${cwd}/.everytest/last-run.json`, 'utf8')).tests[0].steps.find(({ title }) => title.endsWith('.tap()'));
    const asked = readFileSync('/tmp/asked.txt', 'utf8').trim().split('\n').map((line) => line.split(' '));
    if (round < 0) continue;
    seen[name].push(step.duration);
    touches[name].push(asked.filter(([, , what]) => what === 'touch').length);
    console.log(round, name, step.duration.toFixed(0), 'ms:', asked.map(([, took, what]) => `${what} ${took}`).join(', '));
  }
}
for (const [index, name] of names.entries()) {
  const all = seen[name];
  console.log(`== ${name}: ${middle(all).toFixed(0)} ms (${Math.min(...all).toFixed(0)}-${Math.max(...all).toFixed(0)}), touches ${[...new Set(touches[name])].join('/')}`);
  if (!index) continue;
  const ratios = all.map((time, round) => time / seen[names[index - 1]][round]), [low, high] = between(ratios);
  console.log(`== ${name} to ${names[index - 1]}: ${middle(ratios).toFixed(3)} (${low.toFixed(3)}-${high.toFixed(3)}), ${high < 1 ? 'FASTER' : 'not proven'}`);
}
