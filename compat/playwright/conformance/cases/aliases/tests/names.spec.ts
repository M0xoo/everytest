import { expect } from '@playwright/test';
import '@/look.css';
import { greeting as special } from '@/special/greeting';
import { test } from '@/fixtures';
import { person } from '#data';
import { person as same } from 'shared/data';

test('files are found by their aliases', async ({ start }, info) => {
  await start.open(person);
  await expect(start.title).toHaveText('Hello Ada');
  expect(special).toBe('Hello');
  expect(same).toBe(person);
  expect(info.timeout).toBe(7_000);
});
