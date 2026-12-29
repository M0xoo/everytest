import { test } from '@playwright/test';

test.describe('a condition is asked once for all tests', () => {
  let isSetUp = false;
  test.skip(() => isSetUp, 'only once');

  test('sets up', () => {
    isSetUp = true;
  });

  test('goes on', () => {});
});

test.describe('a condition with a page is asked before each test', () => {
  let asked = 0;
  test.skip(({ page }) => Boolean(page) && ++asked > 1, 'only the first');

  test('first', () => {});
  test('second', () => {});
});

test.describe('a condition that holds', () => {
  test.skip(({ browserName }) => browserName === 'chromium', 'not here');

  test.beforeAll(() => {
    throw new Error('the hooks are skipped too');
  });

  test('is skipped', () => {});
  test('is skipped as well', () => {});
});

test.describe('a failure that is expected', () => {
  let asked = 0;
  test.fail(() => ++asked === 1, 'all of them fail');

  test('fails', () => {
    throw new Error('as expected');
  });

  test('passes', () => {});
});
