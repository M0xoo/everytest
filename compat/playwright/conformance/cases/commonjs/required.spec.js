const { test, expect } = require('@playwright/test');
const path = require('path');
const { createHash } = require('node:crypto');
const Greeting = require('./pages/greeting');
const { polite } = require('./pages/greeting.js');
const person = require('./person.json');

test.describe('CommonJS', () => {
  test('page objects', async ({ page }) => {
    const greeting = new Greeting(page);
    await greeting.greet(person.name);
    await expect(greeting.answer).toHaveText(polite('Ada'));
  });

  test('modules of Node', () => {
    expect(path.join('a', '..', 'b')).toBe('b');
    expect(path.basename(__filename)).toBe('required.spec.js');
    expect(createHash('sha1').update('a').digest('hex')).toBe('86f7e437faa5a7fce15d1ddcb9eaeaea377667b8');
    expect(require('./settings').address).toContain('4313');
  });
});
