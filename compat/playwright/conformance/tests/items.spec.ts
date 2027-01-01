import { runInThisContext } from 'node:vm';
import { expect, test } from '@playwright/test';

const made = (size: number): Uint8Array => runInThisContext('(size) => new Uint8Array(size).fill(255)')(size);
const write = runInThisContext('(array, at, value) => { array[at] = value; }') as (array: Uint8Array, at: number, value: number) => void;
const writeLater = runInThisContext('(array, at, value) => { setTimeout(() => { array[at] = value; }, 20); }') as typeof write;

test('looks at every pixel of a picture', () => {
  test.setTimeout(15_000);
  const picture = made(400_000);
  write(picture, 399_998, 7);
  let dark = 0;
  for (let index = 0; index < picture.length; index += 4) {
    if (picture[index] < 250 || picture[index + 1] < 250 || picture[index + 2] < 250) dark += 1;
  }
  expect(dark).toBe(1);
});

test('an item is always the one that is there now', async () => {
  const array = made(3000);
  expect([array[0], array[1], array[2999], array[3000], array.length]).toEqual([255, 255, 255, undefined, 3000]);
  write(array, 1, 7);
  expect([array[0], array[1]]).toEqual([255, 7]);
  array[2] = 8;
  expect([array[0], array[1], array[2]]).toEqual([255, 7, 8]);
  const same = array.subarray(1, 3);
  expect(same[0]).toBe(7);
  write(array, 1, 9);
  expect([same[0], array[1]]).toEqual([9, 9]);
  writeLater(array, 0, 1);
  expect(array[0]).toBe(255);
  await expect.poll(() => array[0]).toBe(1);
});

test('a long walk sees every item once, also what is written on the way', () => {
  for (const kind of ['Uint8Array', 'Uint8ClampedArray', 'Int16Array']) {
    const array = runInThisContext(`${kind}.from({ length: 30_001 }, (_, at) => at % 100)`) as Uint8Array;
    let sum = 0;
    for (let index = 0; index < array.length; index++) {
      if (index === 20_000) write(array, 20_001, 101);
      sum += array[index];
    }
    expect([sum, array[30_001]]).toEqual([1_485_100, undefined]);
  }
});

test('items of other arrays of numbers', () => {
  const numbers = runInThisContext('new Float64Array([0.5, NaN, -0])') as Float64Array;
  expect([numbers[0], numbers[1], numbers[2]]).toEqual([0.5, NaN, -0]);
  const large = runInThisContext('new BigInt64Array([1n, 2n ** 60n])') as BigInt64Array;
  expect([String(large[0]), String(large[1])]).toEqual(['1', '1152921504606846976']);
});

test('the number of a decimal from a package', () => {
  const made = runInThisContext(`(value) => {
    class Decimal {
      toStringTag = '[object Decimal]';
      constructor(value) { this.value = value; }
      valueOf() { return String(this.value); }
    }
    return { price: new Decimal(value) };
  }`) as (value: number) => { price: { value: number } };
  const { price } = made(12.5);
  expect([Number(price), Number(price).toFixed(2), price.value]).toEqual([12.5, '12.50', 12.5]);
  price.value = 3;
  expect(Number(price)).toBe(3);
  expect(Number(made(NaN).price)).toBeNaN();
});

test('a walk through two arrays at once', () => {
  const [one, two] = [made(60_000), made(60_000)];
  write(two, 59_999, 7);
  let sum = 0;
  for (let at = 0; at < one.length && at < two.length; at++) {
    if (at === 30_000) write(one, 30_001, 5);
    if (at === 40_000) two[40_001] = 6;
    sum += one[at] - two[at];
  }
  expect(sum).toBe(248 - 250 + 249);
});

test('functions that go through an array', () => {
  const array = made(5000);
  write(array, 4999, 7);
  const dark = (numbers: Uint8Array, limit: number): number | undefined => {
    for (let at = 0; at < numbers.length; at++) if (numbers[at] < limit) return at;
  };
  expect([dark(array, 250), dark(array, 5), dark(made(10), 256)]).toEqual([4999, undefined, 0]);
  function difference(a: Uint8Array, b: Uint8Array) {
    let sum = 0;
    let at = 0;
    while (at < a.length) { sum += Math.abs(a[at] - b[at]); at += 1; }
    return sum;
  }
  expect(difference(array, made(5000))).toBe(248);
  const last = (numbers: Uint8Array, kind: string) => {
    let seen = 0;
    for (let at = 0; at < numbers.length; at++) { if (numbers[at] === 7) break; seen += 1; }
    if (kind === 'text') return `${seen}` ? kind + seen : null;
    return kind === 'null' ? null : kind === 'nothing' ? undefined : kind === 'zero' ? -0 : kind === 'NaN' ? 0 / 0 : kind === 'yes' ? seen > 1 : seen / 0;
  };
  const kinds = ['null', 'nothing', 'zero', 'NaN', 'yes', 'endless'];
  expect(kinds.map((kind) => last(array, kind))).toEqual([null, undefined, -0, NaN, true, Infinity]);
});

test('functions that do more than look at an array', () => {
  const array = made(5000);
  let calls = 0;
  const counted = (numbers: Uint8Array) => { for (let at = 0; at < 2000; at++) calls += numbers[at] - 254; return calls; };
  expect([counted(array), counted(array), calls]).toEqual([2000, 4000, 4000]);
  const clear = (numbers: Uint8Array) => { for (let at = 0; at < 2; at++) numbers[at] = 0; return numbers[0]; };
  expect([clear(array), array[1], array[2]]).toEqual([0, 0, 255]);
  const same = (numbers: Uint8Array) => { for (let at = 0; at < 4000; at++) if (at === 3000) return numbers; };
  expect(same(array) === array).toBe(true);
  const wrong = (numbers: Uint8Array, limit?: any) => {
    for (let at = 0; at < numbers.length; at++) {
      if (at === 3000 && limit.size > numbers[at]) return at;
    }
  };
  let error: any;
  try { wrong(array); } catch (caught) { error = caught; }
  expect(error).toBeInstanceOf(TypeError);
  expect(error.message).toBe("Cannot read properties of undefined (reading 'size')");
});

test('looks at 32 million numbers in no time', () => {
  test.setTimeout(10_000);
  const hasInk = (rgba: Uint8Array) => {
    for (let index = 0; index < rgba.length; index += 4) {
      if (rgba[index] < 250 || rgba[index + 1] < 250 || rgba[index + 2] < 250) return true;
    }
    return false;
  };
  const picture = made(32_000_000);
  expect(hasInk(picture)).toBe(false);
  write(picture, 31_999_996, 0);
  expect(hasInk(picture)).toBe(true);
});
