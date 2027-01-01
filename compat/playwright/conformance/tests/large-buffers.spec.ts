import { createHash, randomFillSync } from 'node:crypto';
import { appendFileSync, closeSync, mkdirSync, openSync, readFileSync, readSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { deflateSync, inflateSync } from 'node:zlib';
import { test, expect } from '@playwright/test';

// A file that Node has to go on with begins anew there, and nothing else in the results tells.
const log = () => join(test.info().project.outputDir, 'large-buffers-starts.txt');
// Small ones are on both sides, large ones stay in Node until somebody looks.
const SIZES = [1000, 300_000];

test.beforeAll(() => {
  mkdirSync(test.info().project.outputDir, { recursive: true });
  appendFileSync(log(), 'start ');
});

const hash = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex');
const madeInNode = (size: number) => inflateSync(deflateSync(Buffer.alloc(size, 1)));

for (const size of SIZES) {
  test(`a function of Node writes into a buffer of ${size}`, () => {
    for (const buffer of [Buffer.alloc(size, 1), madeInNode(size)]) {
      expect(buffer[size - 1]).toBe(1);
      const before = hash(buffer);
      randomFillSync(buffer);
      expect(hash(buffer)).not.toBe(before);
      const text = buffer.toString('hex');
      expect(text).not.toBe('01'.repeat(size));
      expect(createHash('sha256').update(text, 'hex').digest('hex')).toBe(hash(buffer));
    }
  });

  test(`reads a file into a buffer of ${size}`, () => {
    const path = test.info().outputPath('bytes');
    writeFileSync(path, Buffer.alloc(size, 'abc'));
    const buffer = Buffer.alloc(size);
    const file = openSync(path, 'r');
    expect(readSync(file, buffer)).toBe(size);
    closeSync(file);
    expect(buffer.toString('utf8', 0).slice(0, 4)).toBe('abca');
    expect(buffer.equals(readFileSync(path))).toBe(true);
  });

  test(`looks into a buffer of ${size} that Node made`, () => {
    const buffer = madeInNode(size);
    expect(Buffer.isBuffer(buffer)).toBe(true);
    expect([buffer.length, buffer[0], buffer[size]]).toEqual([size, 1, undefined]);
    expect(buffer).toEqual(Buffer.alloc(size, 1));
    expect(buffer.reduce((sum, byte) => sum + byte, 0)).toBe(size);
    let sum = 0;
    for (const byte of buffer) sum += byte;
    expect(sum).toBe(size);
    expect(`${buffer}`).toBe('\u0001'.repeat(size));
    expect(Buffer.concat([buffer, Buffer.from('end')]).length).toBe(size + 3);
    expect(buffer.readUInt16BE(0)).toBe(257);
    const both = { buffer, parts: [buffer] };
    expect(both.parts[0] === both.buffer).toBe(true);
  });

  test(`expects something of a buffer of ${size} that nobody looked into`, async ({ page }) => {
    expect([madeInNode(size), madeInNode(size)]).toHaveLength(2);
    expect(madeInNode(size)).toEqual(Buffer.alloc(size, 1));
    await expect(Promise.resolve(madeInNode(size))).resolves.toHaveLength(size);
    await expect.poll(() => madeInNode(size)).toHaveLength(size);
    const response = { status: () => 201, headers: () => ({ 'content-type': 'text/plain' }), body: async () => madeInNode(size) };
    await page.route('**/answer', (route) => route.fulfill({ response: response as any }));
    await page.route('**/start', (route) => route.fulfill({ body: '', contentType: 'text/html' }));
    await page.goto('http://localhost/start');
    const answer = await page.evaluate(async () => {
      const given = await fetch('/answer');
      return [given.status, (await given.arrayBuffer()).byteLength];
    });
    expect(answer).toEqual([201, size]);
  });

  test(`sends a buffer of ${size} that Node made`, async ({ page }) => {
    const buffer = madeInNode(size);
    await test.info().attach('bytes', { body: buffer, contentType: 'application/octet-stream' });
    await page.route('**/bytes', (route) => route.fulfill({ body: buffer, contentType: 'text/plain' }));
    await page.route('**/start', (route) => route.fulfill({ body: '<input type=file>', contentType: 'text/html' }));
    await page.goto('http://localhost/start');
    expect(await page.evaluate(async () => (await (await fetch('/bytes')).arrayBuffer()).byteLength)).toBe(size);
    await page.locator('input').setInputFiles({ name: 'bytes', mimeType: 'text/plain', buffer });
    expect(await page.locator('input').evaluate((input: HTMLInputElement) => input.files![0].size)).toBe(size);
  });
}

test('none of this made Node begin anew', () => {
  expect(readFileSync(log(), 'utf8')).toBe('start ');
});
