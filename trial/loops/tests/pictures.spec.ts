import fs from 'node:fs';
import { test, expect } from '@playwright/test';
import pixelMatch from 'pixelmatch';
import { PNG } from 'pngjs';
const total: Record<string, number> = {};
const timed = (what: string, f: () => any) => { const at = Date.now(); const r = f(); total[what] = (total[what] ?? 0) + Date.now() - at; return r; };
const hasInk = (rgba: Uint8Array) => {
  for (let index = 0; index < rgba.length; index += 4) {
    if (rgba[index] < 250 || rgba[index + 1] < 250 || rgba[index + 2] < 250) return true;
  }
  return false;
};
test('a page with ink in its middle', ({}, info) => {
  const [width, height] = [2383, 3371];
  const page = new PNG({ width, height });
  const before = width * 200 * 4;
  page.data = Buffer.concat([Buffer.alloc(before, 255), Buffer.alloc(400, 0), Buffer.alloc(width * height * 4 - before - 400, 255)]);
  const image = PNG.sync.write(page);
  const a = timed('read', () => new Uint8Array(PNG.sync.read(image).data));
  const b = timed('read', () => new Uint8Array(PNG.sync.read(image).data));
  const diff = new PNG({ width, height });
  expect(timed('match', () => pixelMatch(a, b, diff.data as unknown as Uint8Array, width, height, { threshold: 0.25 }))).toBe(0);
  timed('write', () => fs.writeFileSync(info.outputPath('d.png'), new Uint8Array(PNG.sync.write(diff))));
  for (let i = 0; i < 5; i++) expect(timed('ink x5', () => hasInk(a))).toBe(true);
  const numbers = Array.from({ length: 200_000 }, (_, i) => i % 7);
  timed('sum x5', () => { for (let n = 0; n < 5; n++) { let sum = 0; for (let i = 0; i < numbers.length; i++) sum += numbers[i]; } });
  timed('text', () => { let text = ''; for (let i = 0; i < 100_000; i++) if (numbers[i] === 3) text += 'x'; return text; });
  console.log('TIMES', JSON.stringify(total));
});
