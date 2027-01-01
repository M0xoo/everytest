import { test } from '@playwright/test';
import { day } from './day';

for (const person of ['Ada', 'Ben', 'Cem', 'Dia', 'Eli', 'Fay', 'Gus', 'Hoa', 'Ida', 'Jon'])
  test(`${person} gets through day 08`, async ({ page }) => day(page, `${person} 08`));
