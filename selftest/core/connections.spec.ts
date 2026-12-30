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
