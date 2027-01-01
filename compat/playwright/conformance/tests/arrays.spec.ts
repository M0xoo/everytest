import { runInThisContext } from 'node:vm';
import { expect, test } from '@playwright/test';

const picture = runInThisContext('(size) => new Uint8Array(size).fill(200)') as (size: number) => Uint8Array;

test('takes twenty pictures of 32 MB from a package in no time', () => {
  test.setTimeout(10_000);
  for (let count = 0; count < 20; count++) expect(picture(32_000_000).length).toBe(32_000_000);
});

test('a text says all that an array holds', () => {
  expect(`${picture(20_000)}`).toHaveLength(79_999);
});
