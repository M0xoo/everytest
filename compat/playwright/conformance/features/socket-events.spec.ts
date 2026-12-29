import { createHash } from 'node:crypto';
import { createServer, type Server } from 'node:http';
import type { AddressInfo, Socket } from 'node:net';
import { expect, test, type WebSocket } from '@playwright/test';

let server: Server;
let address: string;

// Answers a text of up to 125 letters with the same text in capitals, `bytes` with bytes, and `bye` by closing.
function talk(socket: Socket) {
  socket.on('error', () => undefined);
  socket.on('data', (data) => {
    const length = data[1] & 0x7f;
    const text = Buffer.from(data.subarray(6, 6 + length).map((byte, at) => byte ^ data[2 + (at % 4)])).toString();
    if ((data[0] & 0x0f) === 8 || text === 'bye') return socket.end(Buffer.from([0x88, 0x00]));
    const answer = text === 'bytes' ? Buffer.from([1, 2, 3]) : Buffer.from(text.toUpperCase());
    socket.write(Buffer.concat([Buffer.from([text === 'bytes' ? 0x82 : 0x81, answer.length]), answer]));
  });
}

test.beforeAll(async () => {
  server = createServer((_, response) => response.writeHead(200, { 'content-type': 'text/html' }).end('<title>host</title>'));
  server.on('upgrade', (request, socket) => {
    if (request.url === '/refused') return socket.end('HTTP/1.1 403 Forbidden\r\n\r\n');
    const key = createHash('sha1').update(`${request.headers['sec-websocket-key']}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`).digest('base64');
    socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${key}\r\n\r\n`);
    talk(socket as Socket);
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  address = `127.0.0.1:${(server.address() as AddressInfo).port}`;
});

test.afterAll(() => {
  server.close();
});

test.beforeEach(({ page }) => page.goto(`http://${address}/`));

const open = (url: string) => new Promise<void>((resolve) => {
  const socket = ((window as any).socket = new WebSocket(url));
  socket.onopen = socket.onerror = () => resolve();
});

test('tells of a socket and what goes over it', async ({ page }) => {
  const frames: [string, string | Buffer][] = [];
  page.on('websocket', (socket) => {
    socket.on('framesent', ({ payload }) => frames.push(['sent', payload]));
    socket.on('framereceived', ({ payload }) => frames.push(['received', payload]));
  });
  const [socket] = await Promise.all([page.waitForEvent('websocket'), page.evaluate(open, `ws://${address}/talk`)]);
  expect(socket.url()).toBe(`ws://${address}/talk`);
  expect(socket.isClosed()).toBe(false);
  const [received] = await Promise.all([
    socket.waitForEvent('framereceived', { predicate: ({ payload }) => payload === 'HELLO' }),
    page.evaluate(() => (window as any).socket.send('hello')),
  ]);
  expect(received.payload).toBe('HELLO');
  await Promise.all([socket.waitForEvent('framereceived'), page.evaluate(() => (window as any).socket.send('bytes'))]);
  expect(frames.map(([way, payload]) => [way, payload.toString('hex' as any)])).toEqual([
    ['sent', 'hello'], ['received', 'HELLO'], ['sent', 'bytes'], ['received', '010203'],
  ]);
  const closed: WebSocket[] = [];
  socket.on('close', (which) => closed.push(which));
  await Promise.all([socket.waitForEvent('close'), page.evaluate(() => (window as any).socket.send('bye'))]);
  expect(closed).toEqual([socket]);
  expect(socket.isClosed()).toBe(true);
});

test('tells what went wrong', async ({ page }) => {
  const errors: string[] = [];
  page.on('websocket', (socket) => socket.on('socketerror', (error) => errors.push(error)));
  await page.evaluate(open, `ws://${address}/refused`);
  await expect.poll(() => errors.length).toBe(1);
  expect(errors[0]).toContain('403');
});

test('tells what went wrong while the test was busy', async ({ page }) => {
  const errors: string[] = [];
  page.on('websocket', (socket) => socket.on('socketerror', (error) => errors.push(error)));
  await page.evaluate(open, `ws://${address}/refused`);
  const end = Date.now() + 300;
  while (Date.now() < end);
  await expect.poll(() => errors.length).toBe(1);
});

test('stops waiting when the socket closes', async ({ page }) => {
  const [socket] = await Promise.all([page.waitForEvent('websocket'), page.evaluate(open, `ws://${address}/talk`)]);
  const waiting = socket.waitForEvent('framesent', { predicate: () => false }).catch((error) => error.message);
  await page.evaluate(() => (window as any).socket.close());
  expect(await waiting).toContain('Socket closed');
});

test('stops waiting when the page closes', async ({ page }) => {
  const [socket] = await Promise.all([page.waitForEvent('websocket'), page.evaluate(open, `ws://${address}/talk`)]);
  const outcome = (wait: Promise<unknown>) => wait.then(() => 'came', (error) => error.message);
  const waiting = [socket.waitForEvent('framesent'), page.waitForEvent('popup'), page.waitForRequest('**/never'), page.waitForEvent('close')];
  const outcomes = Promise.all(waiting.map(outcome));
  await page.close();
  const [frame, popup, request, close] = await outcomes;
  for (const message of [frame, popup, request]) expect(message).toContain('Target page, context or browser has been closed');
  expect(close).toBe('came');
});

test('tells a listener put first before the others', async ({ page }) => {
  const told: string[] = [];
  page.on('websocket', () => told.push('second'));
  page.prependListener('websocket', () => told.push('first'));
  await Promise.all([page.waitForEvent('websocket'), page.evaluate(open, `ws://${address}/talk`)]);
  expect(told).toEqual(['first', 'second']);
});
