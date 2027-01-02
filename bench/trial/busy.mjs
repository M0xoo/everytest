// Loaded before the API server: says when its first request came, when its last answer left and how busy it was in between.
import { channel } from 'node:diagnostics_channel';
import { performance } from 'node:perf_hooks';

const now = () => Number(process.hrtime.bigint()) / 1e6;
let first, last, connections, requests, loop, used;
const reset = () => { first = last = undefined; connections = requests = 0; };
reset();
channel('net.server.socket').subscribe(() => connections++);
channel('http.server.request.start').subscribe(() => {
  requests++;
  if (first !== undefined) return;
  first = now();
  loop = performance.eventLoopUtilization();
  used = process.cpuUsage();
});
let busy, cpu;
channel('http.server.response.finish').subscribe(() => {
  last = now();
  if (first === undefined) return;
  busy = performance.eventLoopUtilization(loop).active;
  const { user, system } = process.cpuUsage(used);
  cpu = (user + system) / 1000;
});
process.on('message', (word) => {
  process.send({ first, last, connections, requests, busy, cpu });
  if (word === 'reset') reset();
});
