import { expect, test } from '@playwright/test';
import { createServer } from 'node:http';
import { sep } from 'node:path';

const order: string[] = [];

test.describe('a group that makes something of Node', () => {
  const server = createServer(() => {});
  order.push('group');
  test('is in its group', ({}, info) => {
    expect(info.titlePath.slice(-2)).toEqual(['a group that makes something of Node', 'is in its group']);
    expect(server.listening).toBe(false);
  });
  test.describe('and one inside', () => {
    const other = createServer(() => {});
    test('is there too', () => expect(other.listening).toBe(false));
  });
});
order.push(`after${sep}`);

test('comes after its groups', ({}, info) => {
  expect(info.titlePath.at(-2)).toContain('declares-slowly.spec.ts');
  expect(order).toEqual(['group', `after${sep}`]);
});
