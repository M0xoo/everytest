import { expect, test } from '@playwright/test';

const greeting = process.env.GREETING;

test('files imported for what they do set variables for the tests', () => {
  expect(greeting).toBe('hello');
  expect(process.env.ANSWER).toBe('42');
});
