import { expect, test } from '@playwright/test';

const after = <T>(delay: number, value: T) => new Promise<T>((resolve) => setTimeout(() => resolve(value), delay));
const failing = (delay: number, message: string) => after(delay, 0).then(() => { throw new Error(message); });

test('combines promises', async () => {
  expect(await Promise.race([after(60, 'slow'), after(5, 'fast')])).toBe('fast');
  await expect(Promise.race([after(60, 'slow'), failing(5, 'early')])).rejects.toThrow('early');
  expect(await Promise.race(['now', after(5, 'later')])).toBe('now');
  expect(await Promise.any([failing(1, 'no'), after(9, 'yes')])).toBe('yes');
  await expect(Promise.any([failing(1, 'no'), failing(2, 'neither')])).rejects.toThrow('All promises were rejected');
  const all = Promise.all([after(5, 1), 2, after(1, 3)]);
  expect(await all).toEqual([1, 2, 3]);
  expect(await Promise.all([])).toEqual([]);
  const settled = await Promise.allSettled([after(1, 'a'), failing(1, 'b')]);
  expect(settled.map((one) => one.status)).toEqual(['fulfilled', 'rejected']);
  expect(settled[0]).toEqual({ status: 'fulfilled', value: 'a' });
  expect((settled[1] as PromiseRejectedResult).reason.message).toBe('b');
});

test('makes promises', async () => {
  expect(await Promise.resolve(1).then((one) => one + 1)).toBe(2);
  expect(await Promise.reject(new Error('no')).catch((error) => error.message)).toBe('no');
  const { promise, resolve } = Promise.withResolvers<string>();
  setTimeout(() => resolve('done'), 5);
  expect(await promise).toBe('done');
  await expect(new Promise(() => { throw new Error('at once'); })).rejects.toThrow('at once');
});

test('reads numbers in any base', () => {
  expect(['ff', '0x1f', ' -12px', '102', 'z', '', '08'].map((text) => [parseInt(text, 16), parseInt(text), parseInt(text, 2), parseInt(text, 36)])).toEqual([
    [255, NaN, NaN, 555], [31, 31, 0, 42819], [-18, -12, -1, -50181], [258, 102, 2, 1298], [NaN, NaN, NaN, 35], [NaN, NaN, NaN, NaN], [8, 8, 0, 8],
  ]);
});
