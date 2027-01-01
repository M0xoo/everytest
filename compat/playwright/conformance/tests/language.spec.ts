import * as path from 'node:path';
import fs from 'node:fs';
import { expect, test } from '@playwright/test';

test('takes values apart into what is there already', () => {
  let first = 0, rest: number[] = [], name = '', other: any = {};
  const box = { last: 0 };
  [first, , ...rest] = [1, 2, 3, 4];
  expect([first, rest]).toEqual([1, [3, 4]]);
  ({ name, missing: box.last = 7, ...other } = { name: 'Ada', a: 1 } as any);
  expect([name, box.last, other]).toEqual(['Ada', 7, { a: 1 }]);
  let [a, b] = [1, 2];
  [a, b] = [b, a];
  expect([a, b]).toEqual([2, 1]);
});

test('removes members and calculates with bits', () => {
  const thing: any = { a: 1, b: 2 };
  expect(delete thing.a).toBe(true);
  expect(thing).toEqual({ b: 2 });
  expect([6 & 3, 6 | 3, 6 ^ 3, ~6, 1 << 31, -8 >> 1, -8 >>> 28, 2 ** 32 | 0, 1 << 33]).toEqual([2, 7, 5, -7, -2147483648, -4, 15, 0, 2]);
});

test('goes round at least once', () => {
  const seen: number[] = [];
  let round = 0;
  do {
    if (++round === 2) continue;
    seen.push(round);
  } while (round < 4);
  do seen.push(round); while (false);
  expect(seen).toEqual([1, 3, 4, 4]);
});

test('imports in the middle of a test', async () => {
  const { digest } = await import('./support/store');
  expect(digest('everytest')).toHaveLength(8);
  expect((await import('node:path')).basename('/a/b.txt')).toBe('b.txt');
});

test('reads what an address holds', () => {
  expect(decodeURIComponent('a%20b%2F%C3%A9')).toBe('a b/é');
  expect(decodeURI('a%20b%2F')).toBe('a b%2F');
  expect(() => decodeURIComponent('%')).toThrow('URI malformed');
});

test('uses modules of Node as a whole', () => {
  expect(path.join('a', '..', 'b')).toBe('b');
  expect(path.posix.basename('/a/b.txt', '.txt')).toBe('b');
  expect(fs.existsSync(path.resolve('playwright.config.ts'))).toBe(true);
  expect(JSON.parse(fs.readFileSync('package.json', 'utf8')).private).toBe(true);
});

test('goes through things one by one', () => {
  const map = new Map([['a', 1], ['b', 2]]);
  const keys = map.keys();
  expect(keys.next()).toEqual({ value: 'a', done: false });
  expect([...keys]).toEqual(['b']);
  expect(keys.next().done).toBe(true);
  expect(Array.from(map.values()).concat(3)).toEqual([1, 2, 3]);
  const seen: string[] = [];
  for (const [index, item] of ['x', 'y'].entries()) seen.push(index + item);
  for (const [key, value] of new URLSearchParams('q=tea&n=2')) seen.push(key + value);
  for (const [, digit] of 'a1b2'.matchAll(/[a-z](\d)/g)) seen.push(digit);
  expect(seen).toEqual(['0x', '1y', 'qtea', 'n2', '1', '2']);
  map.delete(map.keys().next().value!);
  expect(map.size).toBe(1);
});

test('where a list has something last', () => {
  expect([[1, 2, 1].findLastIndex(one => one === 1), [1].findLastIndex(one => one > 1), [, 1].findLastIndex(one => one === undefined)]).toEqual([2, -1, 0]);
});

test('the order of Buffers', () => {
  const sorted = ['b', 'ä', 'a', 'a%'].map(one => Buffer.from(one)).sort(Buffer.compare);
  expect(sorted.map(String)).toEqual(['a', 'a%', 'b', 'ä']);
  expect(Buffer.compare(Buffer.from('a'), Buffer.from('a'))).toBe(0);
});

test('loops that count', () => {
  const later: (() => number)[] = [];
  for (let i = 0; i < 3; i++) later.push(() => i);
  expect(later.map(one => one())).toEqual([0, 1, 2]);
  const bytes = new Uint8Array([7, 300, 9]);
  let sum = 0;
  for (let i = 0; i < bytes.length + 1; i += 1) sum += bytes[i] ?? 0.5;
  expect(sum).toBe(60.5);
  let text = 'a';
  for (let i = 2; i > 0; i--) text += i;
  expect(text).toBe('a21');
  let changes = 0;
  const next = () => ++changes;
  for (let i = 0; i < 2; i++) if (changes < next() && !(bytes[i] === 7 && changes > 5)) changes += 1;
  expect(changes).toBe(4);
  for (let i = 0; i < 4; i++) { i += 1; changes = i; }
  expect(changes).toBe(3);
});

test('waits in a loop keep the variables of their turn', async () => {
  const seen: number[] = [];
  const all: Promise<void>[] = [];
  for (let i = 0; i < 3; i++) all.push((async () => { await null; seen.push(i); })());
  await Promise.all(all);
  expect(seen).toEqual([0, 1, 2]);
});

test('where a text has a pattern', () => {
  const second = /b/g;
  second.lastIndex = 3;
  expect(['a b'.search(/b/), '🛒 b'.search(second), 'a'.search(/b/), ''.search(/$/)]).toEqual([2, 3, -1, 0]);
  expect(second.lastIndex).toBe(3);
});

test('JSON with changes on the way', () => {
  const value = { a: 1, b: [1, { a: 'x', c: null }], d: undefined };
  expect(JSON.stringify(value, null, '\t')).toBe('{\n\t"a": 1,\n\t"b": [\n\t\t1,\n\t\t{\n\t\t\t"a": "x",\n\t\t\t"c": null\n\t\t}\n\t]\n}');
  expect(JSON.stringify(value, ['b', 'a'])).toBe('{"b":[1,{"a":"x"}],"a":1}');
  expect(JSON.stringify(value, (key, part) => (typeof part === 'number' ? part + 1 : key === 'c' ? undefined : part))).toBe('{"a":2,"b":[2,{"a":"x"}]}');
  expect(JSON.stringify({ a: 1 }, function (key, part) { return key ? `${this.a}` : part; })).toBe('{"a":"1"}');
  expect(JSON.parse('{"a":[1,2],"b":"2"}', (key, part) => (key === 'b' ? undefined : typeof part === 'number' ? part * 2 : part))).toEqual({ a: [2, 4] });
});

const many = Array.from({ length: 300 }, (_, at) => at);
let declared = 0;
test.describe('a long list', () => {
  for (const _ of many) test.describe('one of many', () => void declared++);
});

test('all of a long list is declared', () => {
  expect(declared).toBe(300);
});

class Shelf {
  static Book = class Book {
    pages = 3;
    constructor(readonly title: string) {}
    itself() { return Book; }
  };
  first = new Shelf.Book('first');
}

test('classes that are values', () => {
  const { first } = new Shelf();
  expect([first.title, first.pages, first.itself() === Shelf.Book, first instanceof Shelf.Book]).toEqual(['first', 3, true, true]);
  const longer = (by: number) => new (class extends Shelf.Book {
    get length() { return this.pages + by; }
  })('second');
  expect([longer(1).length, longer(2).length, longer(1).title, longer(1) instanceof Shelf.Book]).toEqual([4, 5, 'second', true]);
  expect(Shelf.Book.name).toBe('Book');
});

test('what is there for every file, read from globalThis', () => {
  const btoa = () => 'my own';
  expect([globalThis.btoa('tea'), global.atob('dGVh'), btoa()]).toEqual(['dGVh', 'tea', 'my own']);
  expect(globalThis.process === process).toBe(true);
  expect(new globalThis.URL('/b', 'http://a.test').href).toBe('http://a.test/b');
  expect(typeof globalThis.setTimeout).toBe('function');
});
