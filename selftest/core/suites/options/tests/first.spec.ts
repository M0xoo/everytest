import { existsSync, writeFileSync, mkdirSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import { two } from './support';

test('passes', () => expect(two).toBe(2));
test('fails', () => expect(two).toBe(3));
test('is flaky', ({}, info) => {
  mkdirSync(info.outputDir, { recursive: true });
  expect(info.retry).toBe(1);
});
test('takes a while', async () => {
  await new Promise((resolve) => setTimeout(resolve, Number(process.env.WHILE ?? 2000)));
});
test('says where it is', ({}, info) => {
  const place = { output: info.outputDir.split(/[\\/]/).slice(-2).join('/'), round: info.repeatEachIndex, timeout: info.timeout };
  if (process.env.PLACES) writeFileSync(`${process.env.PLACES}/${info.repeatEachIndex}-${existsSync(info.outputDir)}`, JSON.stringify(place));
});
test('compares', () => expect('new').toMatchSnapshot('stored.txt'));
test('has a name that is so long that no folder should be called like that, even_with: odd - characters', ({}, info) => {
  if (process.env.PLACES) writeFileSync(`${process.env.PLACES}/long`, info.outputDir.split(/[\\/]/).at(-1)!);
});
