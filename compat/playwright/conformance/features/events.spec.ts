import { expect, test } from '@playwright/test';
import { EventEmitter } from 'events';
test('events', () => {
  const e = new EventEmitter();
  let n = 0;
  e.on('a', (x) => (n += x));
  e.emit('a', 2);
  expect(n).toBe(2);
});
