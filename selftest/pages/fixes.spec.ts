// What to fix, and the runs of an account.
import { expect, test } from './shop';

test('says what to fix, a sentence for each reason', async ({ pages, page }) => {
  await pages.open('/acme');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('3 things to fix');
  await expect(page.getByText('5 of 24 tests fail, for 3 reasons.')).toBeVisible();
  const items = page.locator('.item');
  await expect(items.getByRole('heading')).toHaveText([
    'Step 5 looks for the button “Place order”. The closest is “Pay now”.',
    'Step 4 expects “Delivery free”. It got “Delivery $4.00”.',
    'The program ended with 101',
  ]);
  await expect(items.nth(0)).toContainText('3 tests stop here');
  await expect(items.nth(0)).toContainText('fix-agent');
  // The name of a test is text, whatever it looks like.
  await expect(items.nth(2)).toContainText('<img src=x onerror=alert(1)>');
  await items.nth(0).getByRole('heading').getByRole('link').click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Step 5 looks for the button “Place order”. The closest is “Pay now”.');
});

test('an agent gets all it needs', async ({ pages, page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: async (text: string) => { (window as any).copied = text; } } });
  });
  await pages.open('/acme');
  await page.getByRole('button', { name: 'Copy for agent' }).first().click();
  await expect(page.getByText('Copied. Paste it to your agent.')).toBeVisible();
  const copied = await page.evaluate(() => (window as any).copied);
  expect(copied).toContain('The test "shop › places an order" in checkout.spec.ts:14 fails.');
  expect(copied).toContain("Step 5: page.getByRole('button', { name: 'Place order' }).click()");
  expect(copied).toContain('The closest: button "Pay now"');
  expect(copied).toContain('everytest check checkout.spec.ts:14 --on everytest');
});

test('goes from one to the next with the keys', async ({ pages, page }) => {
  await pages.open('/acme');
  const links = page.locator('.item h2 a');
  await expect(links).toHaveCount(3);
  await page.keyboard.press('j');
  await expect(links.nth(0)).toBeFocused();
  await page.keyboard.press('j');
  await expect(links.nth(1)).toBeFocused();
  await page.keyboard.press('k');
  await expect(links.nth(0)).toBeFocused();
});

test('shows the runs, and earlier ones when asked', async ({ pages, page }) => {
  await pages.open('/acme/runs');
  const rows = page.locator('.runs li');
  await expect(rows).toHaveCount(4);
  await expect(rows.nth(0)).toContainText('not started');
  await expect(rows.nth(1)).toContainText('8 of 12');
  await expect(rows.nth(2)).toContainText('4 fail');
  await expect(rows.nth(3)).toContainText('12 pass');
  await page.getByRole('button', { name: 'Earlier runs' }).click();
  await expect(rows).toHaveCount(6);
  await expect(rows.nth(5)).toContainText('stopped');
  await expect(page.getByRole('button', { name: 'Earlier runs' })).toBeHidden();
});

test('says that there is something new, and moves nothing until somebody asks', async ({ pages, page }) => {
  await pages.open('/acme');
  await expect(page.locator('.item')).toHaveCount(3);
  // The newest run is another one from here on.
  await page.route('**/runs?limit=1', route => route.fulfill({ json: { runs: [{ id: 'r_217', state: 'running' }], more: true } }));
  await expect(page.getByText('There is something new.')).toBeVisible({ timeout: 15_000 });
  await page.getByRole('button', { name: 'Show it' }).click();
  await expect(page.getByText('There is something new.')).toBeHidden();
  await expect(page.locator('.item')).toHaveCount(3);
});

test('a new account says how to begin', async ({ pages, page }) => {
  await pages.open('/mara');
  await expect(page.getByRole('heading', { level: 1 })).toContainText('Nothing has run yet.');
  await expect(page.getByText(`everytest login --server ${pages.address}`)).toBeVisible();
  await expect(page.getByText('everytest check --on everytest')).toBeVisible();
});

test('says the minutes of each account, and opens the last one again', async ({ pages, page }) => {
  await pages.open('/');
  await page.locator('.switch summary').click();
  await expect(page.locator('.switch').getByRole('link', { name: 'Mara' })).toContainText('only you, 5 of 200 minutes');
  await expect(page.locator('.switch').getByRole('link', { name: 'Only looking' })).toContainText('2 people');
  await page.locator('.switch').getByRole('link', { name: 'Tinmug' }).click();
  await expect(page.getByText('138 of 200 minutes used')).toBeVisible();
  await page.goto(`${pages.address}/`);
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('3 things to fix');
});

test('says that a page is not there', async ({ pages, page }) => {
  for (const path of ['/nobody', '/acme/nothing', '/runs/r_1']) {
    await pages.open(path);
    await expect(page.getByRole('heading', { level: 1 })).toHaveText('There is no such page');
  }
});
