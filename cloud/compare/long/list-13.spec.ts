import { test } from '@playwright/test';
import { day } from './day';

for (const person of ['Ada', 'Ben', 'Cem', 'Dia', 'Eli', 'Fay', 'Gus', 'Hoa', 'Ida', 'Jon'])
  test(`${person} gets through day 13`, async ({ page }) => day(page, `${person} 13`));
