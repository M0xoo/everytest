// Stands in for a place that starts a server for a request and ends it after the answer: nothing is left of one for the next.
// usage: node calls.mjs <everytest>, where the server.yml is
import { spawn } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { createServer, request } from 'node:http';

const [everytest] = process.argv.slice(2);
const running = new Set();

/** Starts a server, and answers where it listens. */
function start() {
  const child = spawn(everytest, ['server', 'call.yml'], { stdio: ['ignore', 'pipe', 'pipe'] });
  running.add(child);
  child.on('exit', () => running.delete(child));
  return new Promise((resolve, reject) => {
    let said = '';
    const hear = data => {
      said += data;
      const found = said.match(/listening on (http:\S+)/);
      if (found) resolve({ child, address: found[1] });
    };
    child.stdout.on('data', hear);
    child.stderr.on('data', hear);
    child.stderr.pipe(process.stderr);
    child.on('exit', code => reject(new Error(`the server ended with ${code}\n${said}`)));
  });
}

async function call(from, to) {
  const { child, address } = await start();
  const end = () => child.kill('SIGKILL');
  const { method, headers, url } = from;
  const asked = request(address + url, { method, headers }, answer => {
    to.writeHead(answer.statusCode, answer.rawHeaders);
    answer.pipe(to);
    answer.on('close', end);
  });
  asked.on('error', () => (end(), to.destroy()));
  to.on('close', () => (asked.destroy(), end()));
  from.pipe(asked);
}

const server = createServer((from, to) => {
  call(from, to).catch(error => {
    console.error(error.message);
    to.writeHead(502).end();
  });
});
// Longer than the runner keeps a connection, which would send a request on one that is just being closed.
server.keepAliveTimeout = 120_000;
const config = readFileSync('server.yml', 'utf8');
const port = Number(config.match(/listen: 127\.0\.0\.1:(\d+)/)[1]);
const here = `http://127.0.0.1:${port}`;
writeFileSync('call.yml', `${config.replace(/listen: .*/, `listen: 127.0.0.1:0\naddress: ${here}`)}\nclock: outside\n`);
// What is wrong with the file is said at once.
(await start()).child.kill('SIGKILL');
server.listen(port, '127.0.0.1', () => console.log(`listening on ${here}`));

process.on('SIGTERM', () => {
  for (const child of running) child.kill('SIGKILL');
  process.exit();
});
for (;;) {
  await new Promise(resolve => setTimeout(resolve, 1000));
  await fetch(`${here}/v1/clock`, { method: 'POST' }).catch(() => {});
}
