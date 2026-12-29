// Trial only: where the time of the Android suite goes.
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const binary = resolve(process.argv[2]), cwd = 'bench/suites/android/everytest';
const env = { ...process.env, NO_COLOR: '1' };
for (const name of ['CI', 'GITHUB_ACTIONS']) delete env[name];
const middle = (values) => values.toSorted((a, b) => a - b)[values.length >> 1];
const shell = (command) => spawnSync('adb', ['shell', command], { encoding: 'utf8' });

for (const name of ['window_animation_scale', 'transition_animation_scale', 'animator_duration_scale']) shell(`settings put global ${name} 0`);
const SETTINGS = '-f 0x10008000 -n com.android.settings/.Settings', HOME = '-a android.intent.action.MAIN -c android.intent.category.HOME';
const PARTS = {
  nothing: 'true',
  'home, waited for': `am start -W ${HOME} > /dev/null`,
  'home, not waited for': `am start ${HOME} > /dev/null`,
  'app, waited for': `am start -S -W ${SETTINGS} > /dev/null`,
  'app, not waited for': `am start -S ${SETTINGS} > /dev/null`,
  'home and app, as now': `am start -W ${HOME} > /dev/null; am start -S -W ${SETTINGS} > /dev/null`,
};
const seen = Object.fromEntries(Object.keys(PARTS).map((name) => [name, []]));
for (let round = 0; round < 12; round++) for (const [name, command] of Object.entries(PARTS)) {
  shell(`am start -W ${SETTINGS}`); // each begins with the app in front, as after a test
  spawnSync('sleep', ['0.5']);
  const began = performance.now();
  shell(command);
  if (round > 1) seen[name].push(performance.now() - began);
}
for (const [name, all] of Object.entries(seen)) console.log(`${name.padEnd(24)} ${middle(all).toFixed(0)} ms (${Math.min(...all).toFixed(0)}-${Math.max(...all).toFixed(0)})`);

const print = (steps, depth) => { for (const step of steps) { console.log(`${'  '.repeat(depth)}${step.start.toFixed(0).padStart(6)} ${step.duration.toFixed(0).padStart(6)} ms ${step.title}`); print(step.steps, depth + 1); } };
for (const mode of ['cold', 'cold', 'warm', 'warm', 'warm']) {
  writeFileSync('/tmp/asked.txt', '');
  const began = performance.now();
  const { stdout, stderr, status } = spawnSync(binary, ['check', ...(mode === 'cold' ? ['--no-session'] : [])], { cwd, env, encoding: 'utf8', maxBuffer: 1 << 28 });
  console.log(`\n== ${mode}: ${(performance.now() - began).toFixed(0)} ms in all, exit code ${status}`);
  if (status) console.log((stdout + stderr).slice(-2000));
  for (const test of JSON.parse(readFileSync(`${cwd}/.everytest/last-run.json`, 'utf8')).tests) {
    console.log(`${test.duration.toFixed(0).padStart(8)} ms ${test.title}`);
    print(test.steps, 2);
  }
  let before = 0;
  for (const line of readFileSync('/tmp/asked.txt', 'utf8').trim().split('\n')) {
    const [at, took, ...rest] = line.split(' ');
    before ||= Number(at);
    console.log(`asked  +${String(at - before).padStart(5)} ${took.padStart(5)} ms ${rest.join(' ')}`); // + is the time since the last answer
    before = Number(at) + Number(took);
  }
}
spawnSync(binary, ['stop', '--all'], { env });
