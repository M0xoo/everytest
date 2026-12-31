// How long each step of the end of a program took, from the times the plugin wrote.
import { readFileSync } from 'node:fs';
const done = [], open = new Map();
for (const line of readFileSync(process.argv[2], 'utf8').trim().split('\n')) {
  const [plugin, pid, what, time] = line.split(' ');
  if (pid === '0') continue;
  const key = `${plugin} ${pid}`;
  if (!open.has(key)) open.set(key, { key });
  const one = open.get(key);
  if (what === 'output') { one.first ??= +time; one.last = +time; } else one[what] = +time;
  if (one.told && one.woken) { done.push(one); open.delete(key); }
}
const steps = { 'born to first output': ['born', 'first'], 'life of the program': ['born', 'died'], 'died to woken': ['died', 'woken'], 'woken to heard': ['woken', 'heard'], 'heard to told': ['heard', 'told'], 'died to told': ['died', 'told'] };
console.log(`LATE ${process.argv[3]}: ${done.length} programs, ${open.size} without an end`);
for (const [name, [from, to]] of Object.entries(steps)) {
  const all = done.filter((one) => one[from] && one[to]).map((one) => one[to] - one[from]).sort((a, b) => a - b);
  const at = (part) => all[Math.min(all.length - 1, Math.floor(all.length * part))];
  console.log(`LATE ${name.padEnd(22)} n ${all.length} median ${at(0.5)} p95 ${at(0.95)} p99 ${at(0.99)} most ${all.at(-1)} over 1 s: ${all.filter((time) => time > 1000).length}`);
}
for (const one of done.sort((a, b) => b.told - b.died - (a.told - a.died)).slice(0, 12)) {
  const at = (what) => (one[what] ? one[what] - one.born : '-');
  console.log(`WORST ${one.key}: started ${at('started')} first ${at('first')} last ${at('last')} died ${at('died')} woken ${at('woken')} heard ${at('heard')} told ${at('told')}`);
}
