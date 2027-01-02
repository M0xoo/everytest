// Writes down each second how busy the machine is, as Linux tells it.
import { readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { availableParallelism } from 'node:os';

const lines = [];
const times = () => readFileSync('/proc/stat', 'utf8').split('\n')[0].split(/\s+/).slice(1, 9).map(Number);
let before = times();
setInterval(() => {
  const now = times();
  const spent = now.map((time, at) => time - before[at]);
  before = now;
  const all = spent.reduce((sum, time) => sum + time, 0);
  const share = time => Math.round((100 * time) / all);
  const memory = Object.fromEntries([...readFileSync('/proc/meminfo', 'utf8').matchAll(/^(\w+):\s+(\d+)/gm)].map(([, name, size]) => [name, Number(size)]));
  lines.push({ busy: share(all - spent[3] - spent[4]), stolen: share(spent[7]), waits: Number(readFileSync('/proc/loadavg', 'utf8').split(' ')[0]), used: Math.round((memory.MemTotal - memory.MemAvailable) / 1024), memory: Math.round(memory.MemTotal / 1024) });
  writeFileSync('load.json', JSON.stringify({ processors: availableParallelism(), lines }));
}, 1000);
createServer((_, answer) => answer.end('ok')).listen(4198, '127.0.0.1');
