import { readFileSync } from 'node:fs';
import { test, expect } from '@playwright/test';

// What the page heard when Playwright did the same.
const heard = JSON.parse(readFileSync(`${__dirname}/input.events.json`, 'utf8'));

test.beforeEach(async ({ page }) => { await page.goto('/input'); });
const scenarios = {
  'moves, presses and turns the mouse': async ({ page }) => {
    await page.mouse.move(10, 10);
    await page.mouse.down();
    await page.mouse.move(30, 20, { steps: 2 });
    await page.mouse.up();
    await page.mouse.dblclick(50, 50);
    await page.mouse.click(60, 60, { button: 'right', delay: 5 });
    await page.keyboard.down('Shift');
    await page.mouse.click(70, 70);
    await page.keyboard.up('Shift');
    await page.mouse.wheel(0, 40);
    await expect(page.locator('#log')).toContainText('wheel');
  },
  'holds keys down': async ({ page }) => {
    await page.locator('#text').focus();
    await page.keyboard.down('Shift');
    await page.keyboard.press('a');
    await page.keyboard.press('1');
    await page.keyboard.press('KeyA');
    await page.keyboard.press('Digit1');
    await page.keyboard.up('Shift');
    await page.keyboard.down('b');
    await page.keyboard.down('b');
    await page.keyboard.up('b');
    await page.keyboard.press('Shift+Slash');
    await page.keyboard.press('Control+x', { delay: 5 });
    await page.keyboard.type('?;Z');
    await expect(page.locator('#text')).toHaveValue('a1A!bb??;Z');
  },
  'drags and drops': async ({ page }) => {
    await page.locator('#card').dragTo(page.locator('#bin'));
    await page.locator('#card').dragTo(page.locator('#bin'), { sourcePosition: { x: 3, y: 4 }, targetPosition: { x: 5, y: 6 } });
    await page.dragAndDrop('#card', '#bin');
  },
  'drags by hand': async ({ page }) => {
    await page.locator('#card').hover();
    await page.mouse.down();
    await page.locator('#bin').hover();
    await page.locator('#bin').hover();
    await page.mouse.up();
    await page.mouse.click(10, 10);
  },
  'a page may refuse a drag': async ({ page }) => {
    await page.locator('#fixed').dragTo(page.locator('#bin'));
  },
  'clicks at a place, by force, or not at all': async ({ page }) => {
    await page.locator('#pad').click({ position: { x: 7, y: 9 } });
    await page.locator('#pad').click({ trial: true });
    await page.locator('#pad').hover({ position: { x: 11, y: 12 } });
    await page.locator('#pad').click({ modifiers: ['Shift'], delay: 5 });
    await page.locator('#under').click({ force: true });
    await expect(page.locator('#under').click({ timeout: 200 })).rejects.toThrow();
  },
  'dispatches events, scrolls and selects': async ({ page }) => {
    await page.locator('#under').dispatchEvent('click');
    await page.locator('#under').dispatchEvent('custom');
    await page.locator('#under').dispatchEvent('keydown', { key: 'q' });
    await page.dispatchEvent('#under', 'click');
    await expect(page.locator('#deep')).not.toBeInViewport();
    await page.locator('#deep').scrollIntoViewIfNeeded();
    await expect(page.locator('#deep')).toBeInViewport();
    await page.locator('#text').fill('old');
    await page.locator('#text').selectText();
    await page.keyboard.type('new');
    await expect(page.locator('#text')).toHaveValue('new');
  },
};
for (const [title, run] of Object.entries(scenarios)) {
  test(title, async ({ page }) => {
    await run({ page });
    expect((await page.locator('#log').textContent())!.trim().split('\n').map((line) => line.trim())).toEqual(heard[title]);
  });
}

test('reads and keys come after what appeared is drawn', async ({ page }) => {
  await page.goto('/form');
  await page.evaluate(() => {
    document.body.innerHTML = '<div id="box"></div><input>';
    const box = document.querySelector<HTMLElement>('#box')!;
    const input = document.querySelector('input')!;
    input.focus();
    setTimeout(() => {
      box.innerHTML = '<p>Here</p>';
      requestAnimationFrame(() => {
        box.style.height = '300px';
        input.addEventListener('keydown', () => (box.title = 'heard'));
      });
    }, 100);
  });
  await expect(page.getByText('Here')).toBeVisible();
  expect((await page.locator('#box').boundingBox())!.height).toBe(300);
  await page.keyboard.press('a');
  await expect(page.locator('#box')).toHaveAttribute('title', 'heard');
});

test('fills an input whose value comes when it is drawn', async ({ page }) => {
  await page.evaluate(() => {
    setTimeout(() => {
      const input = document.createElement('input');
      Object.assign(input, { type: 'number', id: 'late' });
      document.body.append(input);
      requestAnimationFrame(() => (input.value = '365'));
    }, 100);
  });
  await expect(page.locator('#late')).toBeVisible();
  await page.locator('#late').fill('30');
  await expect(page.locator('#late')).toHaveValue('30');
});
