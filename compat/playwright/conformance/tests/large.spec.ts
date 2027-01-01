import { runInThisContext } from 'node:vm';
import { expect, test } from '@playwright/test';

const picture = runInThisContext('(size) => Buffer.alloc(size, 7)') as (size: number) => Buffer;
const sum = runInThisContext('(bytes) => bytes.length + bytes[bytes.length - 1]') as (bytes: Uint8Array) => number;

test('gives a package a picture of 32 MB in no time', () => {
  test.setTimeout(10_000);
  expect(sum(new Uint8Array(picture(32_000_000)))).toBe(32_000_007);
});
