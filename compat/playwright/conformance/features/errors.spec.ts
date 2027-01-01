import { errors, expect, test } from '@playwright/test';

test('tells a timeout from other errors', async ({ page }) => {
  const error = await page.locator('nothing').click({ timeout: 50 }).catch((error) => error);
  expect(error).toBeInstanceOf(errors.TimeoutError);
  expect(error).toBeInstanceOf(Error);
  expect(error.name).toBe('TimeoutError');
  const other = await page.evaluate(() => { throw new Error('no'); }).catch((error) => error);
  expect(other instanceof errors.TimeoutError).toBe(false);
});

test('instanceof', () => {
  class Animal {}
  class Dog extends Animal {}
  class Broken extends Error {}
  const seen = [
    new Dog() instanceof Animal, new Animal() instanceof Dog, new Broken() instanceof Error, new TypeError('x') instanceof RangeError,
    [] instanceof Array, {} instanceof Array, [] instanceof Object, new Date() instanceof Date, new Map() instanceof Map,
    new Map() instanceof Set, /x/ instanceof RegExp, Promise.resolve() instanceof Promise, (() => 1) instanceof Function,
    ('a' as any) instanceof String, (1 as any) instanceof Object, (null as any) instanceof Object, Buffer.from('a') instanceof Buffer,
    new URL('http://a.test') instanceof URL,
  ];
  expect(seen).toEqual([true, false, true, false, true, false, true, true, true, false, true, true, true, false, false, false, true, true]);
});

test('errors of its own', async () => {
  class HttpError extends Error {
    extra = 'more';
    constructor(readonly status: number, message: string) {
      super(message);
      this.name = 'HttpError';
    }
    get isServer() { return this.status >= 500; }
    tell() { return `${this.name}: ${this.status} ${this.message}`; }
  }
  class NotFound extends HttpError {
    constructor(what: string) { super(404, `no ${what}`); }
  }
  class Plain extends TypeError {}
  const thrown = await Promise.reject(new NotFound('lamp')).catch((error) => error);
  expect(thrown).toBeInstanceOf(NotFound);
  expect([thrown instanceof HttpError, thrown instanceof Error, thrown instanceof TypeError]).toEqual([true, true, false]);
  expect([thrown.status, thrown.extra, thrown.isServer, thrown.tell()]).toEqual([404, 'more', false, 'HttpError: 404 no lamp']);
  expect(() => { throw new HttpError(500, 'down'); }).toThrow(HttpError);
  expect(() => { throw new HttpError(500, 'down'); }).toThrow('down');
  const plain = new Plain('p');
  expect([plain instanceof TypeError, plain.name, plain.message, String(plain)]).toEqual([true, 'TypeError', 'p', 'TypeError: p']);
  expect((new Error('a', { cause: plain }).cause as Error).message).toBe('p');
});

test('say where they come from', async () => {
  const caught = async (run: () => unknown): Promise<Error> => { try { await run(); } catch (error) { return error as Error; } throw new Error('nothing was thrown'); };
  const nobody = undefined as any;
  const made = await caught(() => { throw new Error('made here'); });
  const raised = await caught(() => nobody.name);
  const read = await caught(() => JSON.parse('{'));
  for (const error of [made, raised, read]) expect(error.stack).toMatch(/errors\.spec\.ts:\d+:\d+/);
  expect(made.stack!.split('\n')[0]).toBe('Error: made here');
  expect(made.message).toBe('made here');
});
