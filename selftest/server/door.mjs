// Stands in for the address of a machine: takes a WebSocket for each program, and runs it in the folder of that machine.
// usage: node door.mjs <folder>, where machines.mjs has its machines
import { createHash, randomBytes } from 'node:crypto';
import { existsSync, readdirSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { constants } from 'node:os';
import { join } from 'node:path';
import { begin } from './machines.mjs';

const [folder] = process.argv.slice(2);
const token = randomBytes(16).toString('hex');
const TEXT = 1;
const BYTES = 2;

/** One message, whole and without a mask, as a server sends it. */
function frame(kind, data) {
  const head = Buffer.alloc(data.length < 126 ? 2 : data.length < 1 << 16 ? 4 : 10);
  head[0] = 0x80 | kind;
  if (head.length === 2) head[1] = data.length;
  else if (head.length === 4) (head[1] = 126), head.writeUInt16BE(data.length, 2);
  else (head[1] = 127), head.writeBigUInt64BE(BigInt(data.length), 2);
  return Buffer.concat([head, data]);
}

/** Calls `on` with the kind and the bytes of each message. */
function listen(socket, first, on) {
  let rest = first;
  const read = () => {
    while (rest.length >= 2) {
      const size = rest[1] & 127;
      const start = { 126: 4, 127: 10 }[size] ?? 2;
      if (rest.length < start) return;
      const length = size === 126 ? rest.readUInt16BE(2) : size === 127 ? Number(rest.readBigUInt64BE(2)) : size;
      const end = start + 4 + length;
      if (rest.length < end) return;
      const mask = rest.subarray(start, start + 4);
      on(rest[0] & 15, Buffer.from(rest.subarray(start + 4, end).map((byte, index) => byte ^ mask[index % 4])));
      rest = rest.subarray(end);
    }
  };
  socket.on('data', data => ((rest = Buffer.concat([rest, data])), read()));
  read();
}

const server = createServer((_, response) => response.writeHead(426).end());
server.on('upgrade', ({ url, headers }, socket, first) => {
  const name = url.slice(1);
  const isOn = existsSync(join(folder, 'on')) && readdirSync(join(folder, 'on')).some(owner => existsSync(join(folder, 'on', owner, name)));
  if (headers['x-aws-proxy-auth'] !== token || !isOn) return socket.end('HTTP/1.1 403 Forbidden\r\nconnection: close\r\n\r\n');
  const accept = createHash('sha1').update(`${headers['sec-websocket-key']}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`).digest('base64');
  socket.write(`HTTP/1.1 101 Switching Protocols\r\nconnection: upgrade\r\nupgrade: websocket\r\nsec-websocket-accept: ${accept}\r\n\r\n`);
  const tell = message => socket.writable && socket.write(frame(TEXT, Buffer.from(JSON.stringify(message))));
  const pulse = setInterval(() => tell({}), 1000);
  let program;
  listen(socket, first, (kind, data) => {
    if (kind === BYTES) return program.stdin.write(data);
    if (kind !== TEXT) return;
    program = begin(folder, name, JSON.parse(data).command);
    program.stdin.on('error', () => {});
    program.stdout.on('data', data => socket.writable && socket.write(frame(BYTES, data)));
    program.stderr.on('data', data => tell({ said: String(data) }));
    program.on('close', (code, signal) => (tell({ ended: { code: code ?? 128 + constants.signals[signal] } }), socket.end()));
  });
  socket.on('error', () => {});
  socket.on('close', () => (clearInterval(pulse), program?.kill()));
});
server.listen(0, '127.0.0.1', () => {
  writeFileSync(join(folder, 'door.json'), JSON.stringify({ url: `http://127.0.0.1:${server.address().port}`, token }));
  console.log(`listening on http://127.0.0.1:${server.address().port}`);
});
