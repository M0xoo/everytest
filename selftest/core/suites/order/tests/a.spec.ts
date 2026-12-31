import { test } from '@playwright/test';
import { note } from './note';

for (const name of ['one', 'two']) test(name, () => note(`a ${name}`));
test.describe('together', () => {
  test.describe.configure({ mode: 'serial' });
  for (const name of ['three', 'four']) test(name, () => note(`a ${name}`));
});
