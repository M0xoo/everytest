// When does the port of a server open, close and stay open, and what happens to a page that is asked for early?
import { spawn } from 'node:child_process';
import http from 'node:http';
import net from 'node:net';
import { setTimeout as sleep } from 'node:timers/promises';

const [cwd, port, rounds] = [process.argv[2], 3000, 24];
const isOpen = (host) =>
  new Promise((resolve) => {
    const socket = net.connect(port, host, () => (socket.destroy(), resolve(true))).on('error', () => resolve(false));
  });
const ask = () =>
  new Promise((resolve) => {
    http.get({ host: 'localhost', port, path: '/', agent: false }, (answer) => (answer.resume(), resolve(answer.statusCode))).on('error', (error) => resolve(error.code));
  });

for (let round = 0; round < rounds; round++) {
  const start = performance.now();
  const at = () => Math.round(performance.now() - start);
  const server = spawn('npm run start:mocks', { cwd, shell: true, detached: true, stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, PORT: port, NODE_ENV: 'test' } });
  const ended = new Promise((resolve) => server.on('exit', resolve));
  const seen = [];
  server.stdout.on('data', (text) => /http:\/\/localhost/.test(text) && seen.push(`${at()} says ready`));
  const wait = [null, 0, 100, 240][round % 4];
  const last = {};
  let first;
  let answer = wait === null ? 'not asked' : undefined;
  while (performance.now() - start < 30_000 && !(first && performance.now() - first > 4000 && answer)) {
    for (const host of ['127.0.0.1', '::1']) {
      const open = await isOpen(host);
      if (open !== (last[host] ?? false)) seen.push(`${at()} ${host} ${open ? 'opens' : 'closes'}`);
      last[host] = open;
      if (open && !first) {
        first = performance.now();
        if (wait !== null) sleep(wait).then(async () => { const asked = at(); const got = await ask(); answer = `asked at ${asked}: ${got} at ${at()}`; });
      }
    }
    await sleep(3);
  }
  console.log(`round ${round}, asks ${wait === null ? 'never' : `${wait} ms after the first opening`}: ${answer}\n    ${seen.join('\n    ')}`);
  process.kill(-server.pid, 'SIGTERM');
  await Promise.race([ended, sleep(5000)]);
  try { process.kill(-server.pid, 'SIGKILL'); } catch {}
  while (await isOpen('127.0.0.1')) await sleep(50);
  await sleep(300);
}
