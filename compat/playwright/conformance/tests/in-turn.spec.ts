import { expect, test } from '@playwright/test';

for (let round = 0; round < 5; round++) {
  test(`text that nobody waits for is there before the next click ${round}`, async ({ page }) => {
    await page.setContent(`
      <button id="open" onclick="setTimeout(() => (root.innerHTML = '<input id=phone>'), 10)">Open</button>
      <div id="root"></div>
      <button id="done" onclick="result.textContent = document.querySelector('#phone')?.value">Done</button>
      <output id="result"></output>`);
    await page.locator('#open').click();
    page.locator('#phone').fill('+1-111-11');
    await page.locator('#done').click();
    await expect(page.locator('#result')).toHaveText('+1-111-11');
  });
}

test('a click that waits for what the next one does', async ({ page }) => {
  await page.setContent(`
    <button id="open" onclick="root.innerHTML = '<button id=late onclick=this.remove()>Late</button>'">Open</button>
    <div id="root"></div>`);
  const late = page.locator('#late').click();
  await page.locator('#open').click();
  await late;
  await expect(page.locator('#late')).toHaveCount(0);
});
