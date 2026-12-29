// Trial only: does a quick swipe move a list exactly as far as a slow one, on an idle and on a busy phone?
import { spawn, spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const binary = resolve(process.argv[2]), cwd = 'bench/trial/distance';
const middle = (values) => values.toSorted((a, b) => a - b)[values.length >> 1];
for (const name of ['window_animation_scale', 'transition_animation_scale', 'animator_duration_scale']) spawnSync('adb', ['shell', `settings put global ${name} 0`]);
writeFileSync('/tmp/windows.txt', '');
const moved = (from, to) => { const shifts = Object.keys(from).filter((text) => text in to).map((text) => from[text] - to[text]); return shifts.length ? shifts.toSorted((a, b) => Math.abs(b) - Math.abs(a))[0] : 'nothing in common'; };
writeFileSync('/tmp/asked.txt', ''); writeFileSync('/tmp/places.txt', '');
{
  const env = { ...process.env, NO_COLOR: '1' };
  for (const name of ['CI', 'GITHUB_ACTIONS']) delete env[name];
  const { stdout, stderr, status } = spawnSync(binary, ['check', '--no-session', '-g', 'bare'], { cwd, env, encoding: 'utf8' });
  console.log('== bare swipe, exit code', status, (stdout + stderr).slice(0, 6000));
  console.log(readFileSync('/tmp/windows.txt', 'utf8').split('\n').slice(-8).join('\n'));
  console.log(readFileSync('/tmp/places.txt', 'utf8').trim().split('\n').slice(-3).join('\n'));
}
let still = 0;
for (const phone of ['idle', 'busy']) {
  const load = phone === 'busy' ? Array.from({ length: 4 }, () => spawn('adb', ['shell', 'while :; do :; done'], { stdio: 'ignore' })) : [];
  for (let round = 0; round < 8; round++) for (const way of round % 2 ? ['slow', 'quick'] : ['quick', 'slow']) {
    const env = { ...process.env, NO_COLOR: '1', ...(way === 'quick' && { QUICK: '1' }) };
    for (const name of ['CI', 'GITHUB_ACTIONS']) delete env[name];
    writeFileSync('/tmp/places.txt', '');
    const { stdout, stderr, status } = spawnSync(binary, ['check', '--no-session', '-g', 'swipes'], { cwd, env, encoding: 'utf8' });
    if (status) { console.log(phone, way, 'FAILED', (stdout + stderr).slice(-1500)); process.exitCode = 1; continue; }
    const seen = readFileSync('/tmp/places.txt', 'utf8').trim().split('\n').map((line) => (line === 'touch' ? line : JSON.parse(line)));
    const said = [];
    seen.forEach((what, index) => {
      if (what !== 'touch') return;
      const next = seen.findIndex((other, at) => at > index && other === 'touch');
      const rest = seen[next < 0 ? seen.length - 1 : next - 2]; // before the next swipe: one look at rest, one for where to swipe
      said.push(`${moved(seen[index - 1], rest)} (at once ${moved(seen[index - 1], seen[index + 1])})`);
    });
    if (said.some((one) => /^(0|nothing)/.test(one))) still++;
    console.log(phone, way.padEnd(5), said.join(' | '));
  }
  for (const one of load) one.kill();
  spawnSync('adb', ['shell', 'pkill -f "while :"']);
}
if (still) { console.log(`== ${still} runs had a swipe that moved nothing: this proves nothing`); process.exitCode = 1; }
