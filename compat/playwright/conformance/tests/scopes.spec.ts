import { test, expect } from '@playwright/test';
import { add, count, names, ping } from './support/ping';
import * as all from './support/ping';

const seen: number[] = [];
for (let i = 0; i < 3; i++) {
  test(`every turn of a loop has its own variable ${i}`, () => {
    seen.push(i);
    expect(seen).toHaveLength(i + 1);
    expect(i).toBe(seen.length - 1);
  });
}

test('closures keep the variables of their turn', () => {
  const functions: (() => number)[] = [];
  for (let i = 0, step = 2; i < 6; i += step) {
    functions.push(() => i);
    if (i === 2) i++;
  }
  expect(functions.map((get) => get())).toEqual([0, 3, 5]);
  const shared: (() => number)[] = [];
  for (var j = 0; j < 2; j++) shared.push(() => j);
  expect(shared.map((get) => get())).toEqual([2, 2]);
});

test('files that import each other', () => {
  expect(ping(3)).toBe('ping pong ping end');
  expect(names().sort()).toEqual(['add', 'count', 'names', 'ping', 'pong']);
});

test('what is imported stays current', () => {
  expect(add()).toBe(1);
  expect(count).toBe(1);
  expect(all.count).toBe(1);
});
