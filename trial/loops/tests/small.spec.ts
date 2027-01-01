import { runInThisContext } from 'node:vm';
import { test } from '@playwright/test';
const made = runInThisContext('(size) => new Uint8Array(size).fill(255)') as (size: number) => Uint8Array;
test('small', () => {
  const times: Record<string, number> = {};
  const timed = (what: string, run: () => void) => { const at = Date.now(); run(); times[what] = Date.now() - at; };
  const sum = (numbers: Uint8Array, count: number) => { let all = 0; for (let at = 0; at < count; at++) all += numbers[at]; return all; };
  const array = made(100_000);
  sum(array, 1);
  timed('4 numbers x5000', () => { for (let n = 0; n < 5000; n++) sum(array, 4); });
  timed('100 numbers x200', () => { for (let n = 0; n < 200; n++) sum(array, 100); });
  timed('900 numbers x100', () => { for (let n = 0; n < 100; n++) sum(array, 900); });
  timed('1100 numbers x100', () => { for (let n = 0; n < 100; n++) sum(array, 1100); });
  timed('100000 numbers x3', () => { for (let n = 0; n < 3; n++) sum(array, 100_000); });
  console.log('TIMES', JSON.stringify(times));
});
