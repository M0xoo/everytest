// Writes down every change of who listens on port 3000, with the time.
import { execFileSync } from 'node:child_process';
import { appendFileSync, readFileSync } from 'node:fs';
const listeners = () =>
  ['/proc/net/tcp', '/proc/net/tcp6'].flatMap((file) =>
    readFileSync(file, 'utf8').split('\n').slice(1).map((line) => line.trim().split(/\s+/)).filter((part) => part[1]?.endsWith(':0BB8') && part[3] === '0A')
      .map((part) => `${part[1].slice(0, -5)}#${part[9]} queue ${parseInt(part[4].split(':')[1], 16)}`));
let last = '';
setInterval(() => {
  const now = listeners().join(', ');
  if (now === last) return;
  last = now;
  const at = Date.now();
  let who = '';
  if (now) try { who = execFileSync('ss', ['-Hltnp', 'sport = :3000'], { encoding: 'utf8' }).replace(/\s+/g, ' ').match(/pid=\d+/g)?.join(' ') ?? 'gone'; } catch {}
  appendFileSync(process.argv[2], `${at} LISTEN ${now || 'nobody'} ${who}\n`);
}, 1);
