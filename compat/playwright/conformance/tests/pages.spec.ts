import { test, expect } from '@playwright/test';

test('waits for late content', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#late')).toHaveText('arrived');
});

test('follows a link', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('link', { name: 'Form' }).click();
  await expect(page).toHaveURL(/form$/);
});

test('fills a form', async ({ page }) => {
  await page.goto('/form');
  await page.getByLabel('Name').fill('Ada');
  await page.getByLabel('Agree').check();
  await page.getByLabel('Colour').selectOption('b');
  await page.getByRole('button', { name: 'Send' }).click();
  await expect(page.getByRole('status')).toHaveText('Hello Ada!');
  await expect(page.getByLabel('Colour')).toHaveValue('b');
  await expect(page.getByRole('button', { name: 'Never' })).toBeDisabled();
});

test('counts and picks items', async ({ page }) => {
  await page.goto('/form');
  await expect(page.locator('li')).toHaveCount(3);
  await expect(page.locator('li').nth(1)).toHaveText('Two');
  await expect(page.locator('li').filter({ hasText: 'Three' })).toBeHidden();
  expect(await page.locator('li').allTextContents()).toEqual(['One', 'Two', 'Three']);
});

for (const visit of [1, 2]) {
  test(`starts without cookies, visit ${visit}`, async ({ page }) => {
    await page.goto('/cookie');
    await expect(page.locator('#seen')).toHaveText('none');
  });
}

test('fails: wrong text', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('heading')).toHaveText('Away');
});

test('fails: ambiguous locator', async ({ page }) => {
  await page.goto('/form');
  await page.locator('li').click();
});

test('fails: disabled button', async ({ page }) => {
  await page.goto('/form');
  await page.getByRole('button', { name: 'Never' }).click({ timeout: 300 });
});

test('a field is not named after what it holds', async ({ page }) => {
  await page.goto('data:text/html,<label>Name <input value=Ada></label><label>Age <input value=36></label>');
  await expect(page.getByRole('textbox', { name: 'Name', exact: true })).toHaveAccessibleName('Name');
  await expect(page.getByRole('textbox', { name: 'Age', exact: true })).toHaveValue('36');
});

test('a page is closed with its context', async ({ browser }) => {
  const context = await browser.newContext();
  const page = await context.newPage();
  let closed = 0;
  page.on('close', () => closed++);
  await context.close();
  expect(page.isClosed()).toBe(true);
  expect(closed).toBe(1);
  await page.close();
  await context.close();
  expect(closed).toBe(1);
});

test('a page that the browser opened takes all of its context along', async ({ browser }) => {
  const page = await browser.newPage();
  await page.goto('/');
  const [opened] = await Promise.all([page.waitForEvent('popup'), page.evaluate(() => void window.open('/form'))]);
  let closed = 0;
  page.on('close', () => closed++);
  await page.close();
  await page.close();
  expect(closed).toBe(1);
  expect(opened.isClosed()).toBe(true);
});
