import { test, expect } from 'everytest';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';

test('sees no other run and nothing of the computer', async () => {
  const mine = process.env.SHOP_KEY!;
  const files = ['same.txt', `${homedir()}/same.txt`, '/tmp/same.txt'];
  expect(files.filter(existsSync)).toEqual([]);
  for (const file of files) writeFileSync(file, mine);
  await fetch(process.env.SHOP!, { method: 'POST' });
  await new Promise((done) => setTimeout(done, 3000));
  for (const file of files) expect(readFileSync(file, 'utf8') === mine).toBe(true);
  expect(await (await fetch(process.env.SHOP!)).text()).toContain('<p>1 orders</p>');
  expect(existsSync(readFileSync('decoy.txt', 'utf8').trim())).toBe(false);
  expect(process.env.NOT_NAMED).toBeUndefined();
  writeFileSync('seen.txt', 'all of it was looked at');
});
