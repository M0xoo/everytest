import { runInThisContext } from 'node:vm';
import { test } from '@playwright/test';

const made = (size: number): Uint8Array => runInThisContext('(size) => new Uint8Array(size).fill(255)')(size);
const write = runInThisContext('(array, at, value) => { array[at] = value; }') as (array: Uint8Array, at: number, value: number) => void;

test('times', () => {
  test.setTimeout(120_000);
  let from = Date.now();
  const marks: string[] = [];
  const mark = (name: string) => { const now = Date.now(); marks.push(name + '=' + (now - from)); from = Date.now(); };
  const array = made(5000);
  mark('made');
  write(array, 4999, 7);
  mark('write');
  let all = 0;
  for (let at = 0; at < 900; at++) all += 1;
  mark('900turns');
  for (let at = 0; at < 900; at++) all += array[at];
  mark('900items');
  const some = (numbers: Uint8Array) => { let sum = 0; for (let at = 0; at < 900; at++) sum += numbers[at]; return sum; };
  some(array);
  mark('function900');
  const many = (numbers: Uint8Array) => { let sum = 0; for (let at = 0; at < 1100; at++) sum += numbers[at]; return sum; };
  many(array);
  mark('function1100');
  many(array);
  mark('again1100');
  const counted = (numbers: Uint8Array) => { for (let at = 0; at < 2000; at++) all += numbers[at]; return all; };
  counted(array);
  mark('impure2000');
  for (let time = 0; time < 20; time++) write(array, time, 1);
  mark('20writes');
  console.log('TIMES ' + marks.join(' '));
});
