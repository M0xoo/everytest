import { once, EventEmitter } from 'node:events';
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
