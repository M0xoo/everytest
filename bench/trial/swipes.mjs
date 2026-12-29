// Trial only: one look or two after each swipe, in turns.
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const binary = resolve(process.argv[2]), cwd = 'bench/suites/android/everytest';
const middle = (values) => values.toSorted((a, b) => a - b)[values.length >> 1];
for (const name of ['window_animation_scale', 'transition_animation_scale', 'animator_duration_scale']) spawnSync('adb', ['shell', `settings put global ${name} 0`]);
const seen = { twice: [], once: [] }, ratios = [];
for (let round = 0; round < 21; round++) {
  const now = {};
  for (const way of round % 2 ? ['twice', 'once'] : ['once', 'twice']) {
    const env = { ...process.env, NO_COLOR: '1', ...(way === 'twice' && { LOOKS_TWICE: '1' }) };
    for (const name of ['CI', 'GITHUB_ACTIONS']) delete env[name];
    writeFileSync('/tmp/asked.txt', '');
    const { stdout, stderr, status } = spawnSync(binary, ['check', '--no-session', '-g', 'scrolls'], { cwd, env, encoding: 'utf8' });
    if (status) { console.log(way, 'FAILED', (stdout + stderr).slice(-1500)); process.exitCode = 1; continue; }
    const step = JSON.parse(readFileSync(`${cwd}/.everytest/last-run.json`, 'utf8')).tests[0].steps.find(({ title }) => title.endsWith('.tap()'));
    const asked = readFileSync('/tmp/asked.txt', 'utf8').trim().split('\n').map((line) => line.split(' ')[2]);
    const count = (what) => asked.filter((name) => name === what).length;
    now[way] = step.duration;
    let before = 0;
    console.log(readFileSync('/tmp/asked.txt', 'utf8').trim().split('\n').map((line) => {
      const [at, took, what] = line.split(' ').map((part, index) => (index < 2 ? Number(part) : part));
      const gap = before ? at - before : 0;
      before = at + took;
      return `${gap > 5 ? `(${gap}) ` : ''}${what} ${took}`;
    }).join(', '));
    console.log(round, way, step.duration.toFixed(0), 'ms', count('look'), 'looks', count('touch'), 'touches');
    if (round) seen[way].push(step.duration); // the first is a warm-up
  }
  if (round && now.once && now.twice) ratios.push(now.once / now.twice);
}
for (const [way, all] of Object.entries(seen)) console.log(`== ${way}: ${middle(all).toFixed(0)} ms (${Math.min(...all).toFixed(0)}-${Math.max(...all).toFixed(0)})`);
console.log(`== once to twice, middle of ${ratios.length} rounds: ${middle(ratios).toFixed(3)}, lower in ${ratios.filter((ratio) => ratio < 1).length}`);
