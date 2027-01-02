// What goes up to a server, and what the server says when it does not take it.
import { spawn } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { connect, type AddressInfo } from 'node:net';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { expect, type Server, test } from './team';

/** The most that a server takes at once. */
const MOST = 4 << 20;

test('what waits for a slow server goes up in requests that it takes', async ({ shape }, info) => {
  test.skip(shape !== 'server', 'the server here is a stand-in');
  const sizes: number[] = [];
  let letGo = () => {};
  const isLetGo = new Promise<void>(resolve => (letGo = resolve));
  const service = createServer(async (request, response) => {
    let size = 0;
    for await (const bytes of request) size += bytes.length;
    if (request.url!.includes('/events')) return response.end('{"state":"running"}');
    // A server from before machines could be reached without it.
    if (request.url!.endsWith('/reach')) return response.writeHead(404).end('{"error":"there is nothing at this address"}');
    if (request.url!.endsWith('/shells')) return response.write('{"shell":"one"}\n');
    sizes.push(size);
    await isLetGo;
    response.end('{}');
  });
  await new Promise<void>(resolve => service.listen(0, '127.0.0.1', resolve));
  const home = info.outputPath('home');
  mkdirSync(join(home, 'everytest/cloud'), { recursive: true });
  const { port } = service.address() as AddressInfo;
  writeFileSync(join(home, 'everytest/cloud/run.json'), JSON.stringify({ server: `http://127.0.0.1:${port}`, key: 'none' }));

  const plugin = spawn(join(dirname(process.env.EVERYTEST_UNDER_TEST!), 'everytest-cloud'), [], {
    env: { ...process.env, XDG_CONFIG_HOME: home },
    stdio: ['pipe', 'pipe', 'inherit'],
  });
  const waiting = new Map<number, (message: any) => void>();
  createInterface({ input: plugin.stdout }).on('line', line => {
    const message = JSON.parse(line);
    waiting.get(message.id)?.(message);
  });
  let last = 0;
  const ask = async (method: string, more: object) => {
    const id = ++last;
    const answer = new Promise<any>(resolve => waiting.set(id, resolve));
    plugin.stdin.write(`${JSON.stringify({ id, method, ...more })}\n`);
    const { result, error } = await answer;
    expect(error).toBeUndefined();
    return result;
  };
  try {
    await ask('hello', { params: { protocol: 1 } });
    const session = await ask('open', { params: { directory: home, options: { host: 'run' } } });
    await ask('call', { session, action: 'start', params: { command: 'cat' } });
    const part = Buffer.alloc(1_100_000).toString('base64');
    for (let sent = 0; sent < 10; sent++) await ask('call', { session, action: 'write', params: { data: part } });
    letGo();
    await expect.poll(() => sizes.reduce((sum, size) => sum + size, 0), { timeout: 20_000 }).toBe(11_000_000);
    expect(Math.max(...sizes)).toBeLessThanOrEqual(MOST);
  } finally {
    plugin.kill();
    service.closeAllConnections();
    service.close();
  }
});

/** Sends a request as it is, whole or not, and answers what comes back. */
function raw(server: Server, headers: string, body: string): Promise<string> {
  const { hostname, port } = new URL(server.address);
  return new Promise((resolve, reject) => {
    let said = '';
    const socket = connect(Number(port), hostname, () =>
      socket.write(`POST /v1/tokens HTTP/1.1\r\nhost: ${hostname}\r\nconnection: close\r\n${headers}\r\n\r\n${body}`),
    );
    socket.on('data', bytes => (said += bytes)).on('close', () => resolve(said)).on('error', reject);
  });
}

test('a server says whether a request was too large, too slow or broken off', async ({ server, shape }) => {
  test.skip(shape !== 'server', 'whatever calls it reads the request there');
  const [large, slow, broken] = await Promise.all([
    raw(server, 'content-length: 65537', ' '.repeat(65537)),
    raw(server, 'content-length: 10', ' '),
    raw(server, 'transfer-encoding: chunked', 'no number\r\n'),
  ]);
  expect(large).toContain('the request is too large: 65536 bytes are the most');
  expect(slow).toContain('the request is too slow: it was not here after 20 seconds');
  expect(broken).toContain('the request broke off');
});
