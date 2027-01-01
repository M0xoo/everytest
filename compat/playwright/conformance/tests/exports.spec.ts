import { execFileSync } from 'node:child_process';
import * as api from '@playwright/test';

const { errors, expect, test } = api;

// What one of them lacks stops every test of a file that imports it.
test('has all that the package of Playwright exports', () => {
  const list = `import * as api from '@playwright/test'; console.log(JSON.stringify([Object.keys(api), Object.keys(api.errors)]))`;
  const [names, kinds] = JSON.parse(execFileSync('node', ['--input-type=module', '--eval', list], { encoding: 'utf8' }));
  expect(names).toContain('chromium');
  expect(names.filter((name: string) => !(name in api))).toEqual([]);
  expect(kinds.filter((name: string) => !(name in errors))).toEqual([]);
});
