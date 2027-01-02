import { once, EventEmitter } from 'node:events';
import { createConnection, createServer, type AddressInfo, type Server } from 'node:net';
import { Readable } from 'node:stream';
import { setTimeout as sleep } from 'node:timers/promises';
import { test, expect } from '@playwright/test';

const answer = async () => {
  await sleep(1);
  return new URL('http://localhost/there');
};

test('goes on after every wait for Node', async () => {
  for (let turn = 0; turn < 50; turn += 1) {
    const emitter = new EventEmitter();
    setTimeout(() => emitter.emit('done', new EventEmitter()), 0);
    expect((await once(emitter, 'done'))[0]?.listenerCount('done')).toBe(0);
    expect((await answer())?.pathname).toBe('/there');
  }
});

test('goes on when many wait for Node at once', async () => {
  for (let turn = 0; turn < 10; turn += 1) {
    const paths = Array.from({ length: 30 }, async () => (await answer())?.pathname);
    expect(new Set(await Promise.all(paths))).toEqual(new Set(['/there']));
  }
});

test('gives Node what a function returns, also if it lives in Node', async () => {
  const read = Readable.from(['four', 'eleven']).map(async (text) => await new Blob([text]).arrayBuffer());
  expect((await read.toArray()).map((bytes) => bytes.byteLength)).toEqual([4, 6]);
});

test('knows an error of many errors, also one of Node', async () => {
  const error = new AggregateError([new Error('one'), new TypeError('two')], 'both');
  expect([error.name, error.message, error.errors.map(({ message }) => message)]).toEqual(['AggregateError', 'both', ['one', 'two']]);
  expect([error instanceof AggregateError, error instanceof Error, error instanceof TypeError]).toEqual([true, true, false]);
  const [refused] = await once(createConnection({ port: 1, host: 'localhost' }), 'error');
  expect([refused instanceof Error, refused instanceof RangeError]).toEqual([true, false]);
});

test.describe('a server that ends with its tests', () => {
  let server: Server;
  test.beforeAll(async () => {
    server = createServer((socket) => socket.end()).listen(0);
    await once(server, 'listening');
  });
  test.afterAll(async () => {
    const { port } = server.address() as AddressInfo;
    server.close();
    await new Promise<void>((resolve, reject) => {
      createConnection(port)
        .once('connect', () => reject(new Error('it is still there')))
        .once('error', (error: NodeJS.ErrnoException) => {
          const codes = (error instanceof AggregateError ? error.errors : [error]).map(({ code }) => code);
          if (codes.includes('ECONNREFUSED')) resolve();
          else reject(error);
        });
    });
  });
  test('is there', () => {
    expect(server.listening).toBe(true);
  });
});
