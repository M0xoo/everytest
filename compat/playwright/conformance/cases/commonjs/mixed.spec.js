import { expect, test } from '@playwright/test';
import { greet } from './mixed-helper';
import Greeting, { polite } from './pages/greeting';

const { address } = require('./settings');

test('requires files next to imports', async ({ page }) => {
  expect(page.url()).toBe('about:blank');
  const greeting = new Greeting(page);
  await greeting.greet('Bob');
  await expect(greeting.answer).toHaveText(polite('Bob'));
  expect(page.url()).toBe(address);
  expect(greet()).toBe('/mixed-helper.js');
});
