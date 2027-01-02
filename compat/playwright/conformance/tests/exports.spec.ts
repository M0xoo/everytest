import * as api from '@playwright/test';
import { ERRORS, EXPORTS } from './exported.mjs';

const { errors, expect, test } = api;

// What one of them lacks stops every test of a file that imports it.
test('has all that the package of Playwright exports', () => {
  expect(EXPORTS.filter((name) => !(name in api))).toEqual([]);
  expect(ERRORS.filter((name) => !(name in errors))).toEqual([]);
});
