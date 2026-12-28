import { test, expect } from '@playwright/test';

test('dates from parts and texts', () => {
  const date = new Date(2024, 1, 29, 13, 5, 6, 7);
  expect([date.getFullYear(), date.getMonth(), date.getDate(), date.getDay()]).toEqual([2024, 1, 29, 4]);
  expect([date.getHours(), date.getMinutes(), date.getSeconds(), date.getMilliseconds()]).toEqual([13, 5, 6, 7]);
  expect(new Date(2024, 12, 0).getDate()).toBe(31);
  expect(new Date('2024-02-29').toISOString()).toBe('2024-02-29T00:00:00.000Z');
  expect(new Date('2024-02-29T10:00:00+02:00').getUTCHours()).toBe(8);
  expect(new Date('2024-02-29T10:00').getHours()).toBe(10);
  expect(new Date('Feb 29, 2024 10:00 PM').getHours()).toBe(22);
  expect(new Date(date).getTime()).toBe(date.getTime());
  expect(Date.UTC(2024, 0)).toBe(1704067200000);
  expect(Date.parse('Thu, 01 Jan 1970 00:00:01 GMT')).toBe(1000);
  expect(new Date('nothing').getTime()).toBeNaN();
  expect(() => new Date(NaN).toISOString()).toThrow('Invalid time value');
});

test('dates are changed in place', () => {
  const date = new Date(2024, 0, 31, 12);
  expect(date.setMonth(1)).toBe(date.getTime());
  expect([date.getMonth(), date.getDate()]).toEqual([2, 2]);
  date.setDate(date.getDate() - 2);
  expect(date.getDate()).toBe(29);
  date.setHours(25, 61);
  expect([date.getDate(), date.getHours(), date.getMinutes()]).toEqual([1, 2, 1]);
  date.setUTCFullYear(2000);
  expect(date.getUTCFullYear()).toBe(2000);
});

test('dates as text, number and JSON', () => {
  const date = new Date(Date.UTC(2024, 1, 29, 13, 5, 6));
  expect(date.toUTCString()).toBe('Thu, 29 Feb 2024 13:05:06 GMT');
  expect(JSON.stringify({ date, none: new Date(NaN) })).toBe('{"date":"2024-02-29T13:05:06.000Z","none":null}');
  expect(`${date}`).toBe(date.toString());
  expect(date.toString()).toContain(date.toDateString());
  expect(+date).toBe(date.valueOf());
  expect(new Date(2) > new Date(1)).toBe(true);
  expect((date as any) - 1).toBe(date.getTime() - 1);
  expect(new Date(5)).toEqual(new Date(5));
  expect(new Date(5)).not.toEqual(new Date(6));
  expect(date.toLocaleDateString('en-US', { timeZone: 'UTC', dateStyle: 'long' })).toBe('February 29, 2024');
  expect(date.toLocaleDateString('de-DE', { timeZone: 'UTC' })).toBe('29.2.2024');
});

test('dates go to the page and back', async ({ page }) => {
  const date = new Date(1000);
  expect(await page.evaluate((given) => new Date(given.getTime() + 1), date)).toEqual(new Date(1001));
});
