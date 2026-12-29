// Trial only: notes when each message comes to the helper and leaves it, and how long the process has computed by then.
import fs, { appendFileSync } from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import net from 'node:net';
import { join } from 'node:path';

const file = join(process.env.NOTES, `${process.pid}-${Date.now()}.jsonl`);
let held = [];
const flush = () => {
  if (held.length) appendFileSync(file, held.map((one) => `${JSON.stringify(one)}\n`).join(''));
  held = [];
};
const rests = { in: '', out: '' };
function note(way, bytes) {
  const at = performance.timeOrigin + performance.now();
  const { user, system } = process.cpuUsage();
  const lines = (rests[way] + bytes.toString('utf8')).split('\n');
  rests[way] = lines.pop();
  for (const line of lines) {
    const { call, reply, op, name, specifier, callback } = JSON.parse(line);
    held.push({ way, at, bytes: line.length, cpu: (user + system) / 1000, call, reply, what: op ? `${op} ${name ?? specifier ?? ''}`.trim() : callback ? 'callback' : undefined });
  }
  if (held.length > 500) flush();
}
setInterval(flush, 20).unref();
const { emit } = net.Socket.prototype;
net.Socket.prototype.emit = function (event, ...rest) {
  if (event === 'data' && this.remotePort === undefined && this === talk) note('in', rest[0]);
  return emit.call(this, event, ...rest);
};
let talk;
const { createConnection } = net;
net.createConnection = (...given) => {
  const socket = createConnection(...given);
  if (given[0] === process.argv[2]) talk = socket;
  return socket;
};
const { readSync, writeSync } = fs;
const isTalk = (fd) => talk && fd === talk._handle?.fd;
fs.readSync = (fd, ...rest) => {
  const size = readSync(fd, ...rest);
  if (isTalk(fd) && size > 0) note('in', rest[0].subarray(0, size));
  return size;
};
fs.writeSync = (fd, bytes, from = 0, ...rest) => {
  const size = writeSync(fd, bytes, from, ...rest);
  if (isTalk(fd)) note('out', bytes.subarray(from, from + size));
  return size;
};
syncBuiltinESMExports();
