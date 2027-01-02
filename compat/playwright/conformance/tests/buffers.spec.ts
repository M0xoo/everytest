import { Buffer as NodeBuffer } from 'node:buffer';
import { appendFileSync, mkdirSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { join } from 'node:path';
import { runInThisContext } from 'node:vm';
import { expect, test } from '@playwright/test';

// A file that Node has to go on with begins anew there, and nothing else in the results tells.
const log = () => join(test.info().project.outputDir, 'buffers-starts.txt');

test.beforeAll(() => {
  mkdirSync(test.info().project.outputDir, { recursive: true });
  appendFileSync(log(), 'start ');
});

const inNode = (source: string) => runInThisContext(source);
const fill = inNode('(buffer, value) => { buffer.fill(value); }') as (buffer: Buffer, value: number) => void;
const made = (size: number): Buffer => inNode('(size) => process.getBuiltinModule("node:buffer").Buffer.alloc(size, 1)')(size);

test('what Node writes into its own buffer is seen', () => {
  const buffer = made(4);
  const part = buffer.subarray(1, 3);
  expect([buffer[0], buffer.toString('hex'), part.toString('hex')]).toEqual([1, '01010101', '0101']);
  fill(buffer, 99);
  expect([buffer[0], buffer.toString('hex'), part.toString('hex')]).toEqual([99, '63636363', '6363']);
  fill(part, 5);
  expect(buffer.toString('hex')).toBe('63050563');
});

test('what Node writes into a buffer of the test is seen', () => {
  const buffer = Buffer.alloc(4);
  fill(buffer, 7);
  expect(buffer.toString('hex')).toBe('07070707');
  fill(buffer, 8);
  expect(buffer.toString('hex')).toBe('08080808');
});

test('what Node writes later is seen after a wait', async () => {
  const buffer = made(2);
  const later = inNode('(buffer) => new Promise((done) => setTimeout(() => { buffer[1] = 3; done(); }, 20))') as (buffer: Buffer) => Promise<void>;
  await later(buffer);
  expect([...buffer]).toEqual([1, 3]);
});

test('a buffer stays the same one', () => {
  const keeper = inNode('(() => { let kept; return { keep: (buffer) => { kept = buffer; }, give: () => kept, is: (buffer) => buffer === kept }; })()') as {
    keep(buffer: Buffer): void;
    give(): Buffer;
    is(buffer: Buffer): boolean;
  };
  for (const buffer of [made(3), Buffer.from('abc')]) {
    keeper.keep(buffer);
    expect([keeper.is(buffer), keeper.give() === buffer, NodeBuffer.isBuffer(keeper.give())]).toEqual([true, true, true]);
  }
});

test('parts of a buffer are there at once, also in a function that Node calls', () => {
  const hex = (buffer: Buffer) => buffer.subarray(1, 3).map((byte, at) => byte + at).toString('hex');
  expect(hex(made(4))).toBe('0102');
  const heard: string[] = [];
  const tell = inNode('(listener, buffer) => { listener(buffer); }') as (listener: (buffer: Buffer) => void, buffer: Buffer) => void;
  tell((buffer) => heard.push(hex(buffer)), made(4));
  expect(heard).toEqual(['0102']);
});

test('a buffer is filled, whole or in part', () => {
  const hex = (buffer: Buffer) => buffer.toString('hex');
  const buffer = Buffer.alloc(6);
  expect(buffer.fill(7)).toBe(buffer);
  expect(hex(buffer)).toBe('070707070707');
  expect(hex(buffer.fill('ab'))).toBe('616261626162');
  expect(hex(buffer.fill('0102', 'hex'))).toBe('010201020102');
  expect(hex(buffer.fill(Buffer.from([9, 8, 7]), 1, 5))).toBe('010908070902');
  expect(hex(buffer.fill('ff', 4, 'hex'))).toBe('01090807ffff');
  expect(hex(buffer.fill(''))).toBe('000000000000');
  expect(() => buffer.fill(1, 0, 7)).toThrow(RangeError);
  const shared = made(3);
  expect(shared.fill(5)).toBe(shared);
  expect(hex(shared)).toBe('050505');
});

test('a buffer is made of typed arrays and of ArrayBuffers', async () => {
  const numbers = new Uint8Array([1, 2, 3]);
  expect(Buffer.from(numbers)).toEqual(Buffer.from([1, 2, 3]));
  expect(Buffer.concat([Buffer.from('a'), numbers]).toString('hex')).toBe('61010203');
  expect(Buffer.byteLength(numbers)).toBe(3);
  expect(Buffer.from(new TextEncoder().encode('tea')).toString()).toBe('tea');
  expect(Buffer.from(numbers.buffer).toString('hex')).toBe('010203');
  expect(Buffer.from(numbers.buffer, 1, 1).toString('hex')).toBe('02');
  expect(Buffer.from(await new Response('mug').arrayBuffer()).toString()).toBe('mug');
});

test('a server of the test makes buffers of ArrayBuffers too', async ({ request }) => {
  const server = createServer(async (_, response) => {
    const copy = await new Response('from the server').arrayBuffer();
    response.end(Buffer.from(copy));
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const { port } = server.address() as AddressInfo;
  expect(await (await request.get(`http://127.0.0.1:${port}/`)).text()).toBe('from the server');
  server.close();
});

test('none of this made Node begin anew', () => {
  expect(readFileSync(log(), 'utf8')).toBe('start ');
});
