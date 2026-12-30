// A server closes a connection that nobody used for a while. A request that is sent on it just then is lost.
import { expect, freePort, test } from '../project';

// Reads no more shortly before it closes the connection, as a server that is busy just then: the next request is on its way already.
const SERVER = `
import http from 'node:http';
const server = http.createServer((request, response) => {
  response.end(String(request.socket.remotePort));
  if (request.url === '/last') setTimeout(() => request.socket.pause(), 4700);
});
server.keepAliveTimeout = 5000;
server.listen(Number(process.argv[2]), '127.0.0.1');
`;

test('a request is not sent on a connection that the server is about to close', async ({ project }) => {
  const port = await freePort();
  project.write({
    'server.mjs': SERVER,
    'everytest.config.ts': `export default { webServer: { command: 'node server.mjs ${port}', url: 'http://127.0.0.1:${port}/' } };`,
    'a.spec.ts': `import { expect, test } from 'everytest';
test('asks', async ({ request }) => {
  const ask = async path => (await request.get('http://127.0.0.1:${port}' + path)).text();
  const first = await ask('/');
  expect(await ask('/last')).toBe(first);
  await new Promise(resolve => setTimeout(resolve, 5500));
  expect(await ask('/')).not.toBe(first);
});`,
  });
  const { exitCode, said } = await project.check();
  expect(exitCode, said).toBe(0);
});

// Says how long it keeps a connection, which is less than usual, and is busy again when that time is over.
const HASTY = `
import http from 'node:http';
const server = http.createServer((request, response) => {
  response.setHeader('connection', 'keep-alive').setHeader('keep-alive', 'timeout=2');
  response.end(String(request.socket.remotePort));
  if (request.url === '/last') setTimeout(() => request.socket.pause(), 1700);
});
server.keepAliveTimeout = 2000;
server.keepAliveTimeoutBuffer = 0;
server.listen(Number(process.argv[2]), '127.0.0.1');
`;

test('a server says how long it keeps a connection', async ({ project }) => {
  const port = await freePort();
  project.write({
    'server.mjs': HASTY,
    'everytest.config.ts': `export default { webServer: { command: 'node server.mjs ${port}', url: 'http://127.0.0.1:${port}/' } };`,
    'a.spec.ts': `import { expect, test } from 'everytest';
test('asks', async ({ request }) => {
  const ask = async path => (await request.get('http://127.0.0.1:${port}' + path)).text();
  await ask('/');
  const known = await ask('/');
  expect(await ask('/last')).toBe(known);
  await new Promise(resolve => setTimeout(resolve, 1850));
  expect(await ask('/')).not.toBe(known);
});`,
  });
  const { exitCode, said } = await project.check();
  expect(exitCode, said).toBe(0);
});

test('maxRetries sends a request again that the server cut off, and no other', async ({ project }) => {
  const port = await freePort();
  project.write({
    'server.mjs': `import http from 'node:http';
let asked = 0;
http.createServer((request, response) => {
  if (request.url === '/asked') return response.end(String(asked));
  if (request.url === '/start') return response.end(String((asked = 0)));
  asked++;
  if (request.url === '/never' || asked < 3) return request.socket.resetAndDestroy();
  request.pipe(response.writeHead(500));
}).listen(Number(process.argv[2]), '127.0.0.1');`,
    'everytest.config.ts': `export default { webServer: { command: 'node server.mjs ${port}', url: 'http://127.0.0.1:${port}/asked' } };`,
    'a.spec.ts': `import { expect, test } from 'everytest';
test('asks', async ({ request }) => {
  const at = 'http://127.0.0.1:${port}';
  const asked = async () => (await request.get(at + '/asked')).text();
  await expect(request.post(at + '/third', { data: 'a' })).rejects.toThrow();
  expect(await asked()).toBe('1');
  await request.get(at + '/start');
  const answer = await request.post(at + '/third', { data: 'body', maxRetries: 5 });
  expect([answer.status(), await answer.text(), await asked()]).toEqual([500, 'body', '3']);
  await request.get(at + '/start');
  await expect(request.get(at + '/never', { maxRetries: 1 })).rejects.toThrow('Failed after 2 attempt(s)');
  expect(await asked()).toBe('2');
});`,
  });
  const { exitCode, said } = await project.check();
  expect(exitCode, said).toBe(0);
});
