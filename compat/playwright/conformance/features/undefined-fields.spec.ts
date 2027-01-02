import { test, expect } from '@playwright/test';

test('a field that is undefined equals one that is missing, and nothing else', () => {
  const none: { k?: unknown } = { k: undefined };
  expect(none).toEqual({});
  expect({}).toEqual(none);
  expect(none).toEqual({ k: undefined });
  for (const k of [false, null, 0, '', 'x', {}]) {
    expect(none).not.toEqual({ k });
    expect({ k }).not.toEqual(none);
    expect({ a: none }).not.toEqual({ a: { k } });
    expect([none]).not.toContainEqual({ k });
    expect(() => expect(none).toEqual({ k })).toThrow();
  }
  expect(none).not.toEqual({ k: expect.anything() });
  expect({}).not.toStrictEqual(none);
});
