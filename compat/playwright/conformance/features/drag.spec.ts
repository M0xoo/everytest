import { expect, test } from '@playwright/test';
test('drag', async ({ page }) => {
  await page.setContent(
    '<div draggable=true id=a ondragstart="1">a</div><div id=b ondragover="event.preventDefault()" ondrop="document.title=1">b</div>',
  );
  await page.dragAndDrop('#a', '#b');
  expect(await page.title()).toBe('1');
});
