import { expect, test } from '@playwright/test';

test('an element can be one of its own labels', async ({ page }) => {
  await page.setContent(`<span id="what">Date format</span>
    <button id="date" aria-labelledby="what date"><b>MM/DD</b><i hidden>no</i></button>
    <button id="first" aria-labelledby="first what">Pick</button>
    <button id="told" aria-label="Told" aria-labelledby="what told">not this</button>
    <div role="group" id="all" aria-labelledby="what all">Days</div>`);
  await expect(page.getByRole('button', { name: 'Date format MM/DD', exact: true })).toHaveCount(1);
  await expect(page.locator('#date')).toHaveAccessibleName('Date format MM/DD');
  await expect(page.locator('#first')).toHaveAccessibleName('Pick Date format');
  await expect(page.locator('#told')).toHaveAccessibleName('Date format Told');
  await expect(page.locator('#all')).toHaveAccessibleName('Date format Days');
});
