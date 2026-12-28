import { runInThisContext } from 'node:vm';
import { expect, test } from '@playwright/test';

const { open, read } = runInThisContext(`({
  open() {
    const kept = {};
    return { get data() { return { ...kept }; }, set(name, value) { kept[name] = value; } };
  },
  read: (session) => JSON.stringify(session.data),
})`);

test('an object that keeps its state to itself stays the same object', () => {
  const session = open();
  session.set('user', 'Ada');
  expect(session.data).toEqual({ user: 'Ada' });
  expect(read(session)).toBe('{"user":"Ada"}');
});
