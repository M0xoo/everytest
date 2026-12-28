import { expect, test } from '@playwright/test';
import fs from 'fs';
test('streams', async ({}, info) => {
  const p = info.outputPath('a.txt');
  fs.writeFileSync(p, 'one\ntwo');
  let t = '';
  for await (const c of fs.createReadStream(p)) t += c;
  expect(t).toBe('one\ntwo');
});
