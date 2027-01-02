// Lets a connection into the machine: a WebSocket on port 8080 starts one program and passes bytes both ways.
// First comes a text, { command }. After that, binary messages are the program's stdin and stdout; texts from here are
// { said } for its stderr, { ended } when it is over, and {} every few seconds as a sign of life: AWS cuts a silent
// connection after a minute, and says nothing when a machine is gone. AWS lets nobody in without a token for this port.
// The hooks of the machine are on a port of their own, for which nobody gets a token.
import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { constants } from 'node:os';
import { WebSocketServer } from 'ws';

const DOOR = 8080;
const HOOKS = 9000;
const PULSE = 5_000;
const ROOM = 1 << 20;
const TESTER = { uid: 1001, gid: 1001, cwd: '/home/tester' };

/**
 * Tests reach web addresses, but neither AWS's internal addresses nor private networks nor any other port.
 * The kernel of these machines has no nftables, so it is the routes of the user that tests run as.
 */
function closeNetwork() {
  const user = `uidrange ${TESTER.uid}-${TESTER.uid}`;
  const inside = {
    4: ['10.0.0.0/8', '100.64.0.0/10', '169.254.0.0/16', '172.16.0.0/12', '192.168.0.0/16'],
    6: ['fc00::/7', 'fe80::/10'],
  };
  for (const [version, networks] of Object.entries(inside)) {
    const rules = [
      ...networks.map((network) => `rule add pref 100 ${user} to ${network} unreachable`),
      ...[80, 443].map((port) => `rule add pref 200 ${user} ipproto 6 dport ${port} lookup main`),
      `rule add pref 300 ${user} unreachable`,
    ];
    execFileSync('ip', [`-${version}`, '-batch', '-'], { input: `${rules.join('\n')}\n` });
  }
}

/** A real test on a machine that AWS starts to try the picture: what it reads is loaded early from then on. */
let tried;
function tryPicture() {
  const env = { PATH: process.env.PATH, HOME: TESTER.cwd };
  const test = spawn('everytest', ['check', '--no-session', '--timeout', '120000'], { ...TESTER, cwd: '/home/tester/first', env });
  test.on('close', (code) => (tried = code === 0 ? 200 : 500));
  return 503;
}

createServer((request, response) => {
  const hook = request.url.split('/').pop();
  if (hook === 'validate') response.statusCode = tried ??= tryPicture();
  // AWS ends a machine whose hook fails, so none runs with an open network.
  try {
    if (hook === 'run') closeNetwork();
  } catch {
    response.statusCode = 500;
  }
  request.resume();
  response.end();
}).listen(HOOKS);

const door = createServer((_, response) => response.end());
const sockets = new WebSocketServer({ server: door, perMessageDeflate: false });
door.listen(DOOR);

sockets.on('connection', (socket) => {
  let alive = true;
  const pulse = setInterval(() => {
    if (!alive) return socket.terminate();
    alive = false;
    socket.ping();
    socket.send('{}');
  }, PULSE);
  socket.on('pong', () => (alive = true));
  socket.on('error', () => {});
  socket.on('close', () => clearInterval(pulse));
  socket.once('message', (first) => {
    const { command } = JSON.parse(first);
    const env = { PATH: process.env.PATH, HOME: TESTER.cwd, LANG: 'C.UTF-8', SHELL: '/bin/bash' };
    const program = spawn('/bin/sh', ['-c', command], { ...TESTER, env, detached: true });
    const tell = (message) => socket.send(JSON.stringify(message));
    program.on('error', (error) => tell({ ended: { lost: error.message } }));
    program.stdin.on('error', () => {});
    program.stderr.on('data', (text) => tell({ said: String(text) }));
    program.stdout.on('data', (data) => {
      socket.send(data, () => socket.bufferedAmount < ROOM && program.stdout.resume());
      if (socket.bufferedAmount >= ROOM) program.stdout.pause();
    });
    program.on('close', (code, signal) => {
      tell({ ended: { code: code ?? 128 + constants.signals[signal] } });
      socket.close();
    });
    socket.on('message', (data) => {
      if (program.stdin.write(data)) return;
      socket.pause();
      program.stdin.once('drain', () => socket.resume());
    });
    // As over SSH: what is to go on without a connection has a session of its own.
    socket.on('close', () => {
      program.stdin.end();
      try {
        process.kill(-program.pid, 'SIGHUP');
      } catch {}
    });
  });
});
