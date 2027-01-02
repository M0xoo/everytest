// A page that did not load: the failure says which address, why, and which step asked for it.
import { expect, freePort, test } from '../project';

for (const runtime of ['', 'node']) {
  test.describe(runtime ? 'in Node' : 'in Rust', () => {
    test.beforeEach(({ project }) => {
      project.env.EVERYTEST_RUNTIME = runtime || null;
    });

    // Requests are followed from the first page.goto() on, and nobody should have to have called it.
    for (const first of ["goto('data:text/html,' + SHOP)", 'setContent(SHOP)']) {
      test(`a click that leads nowhere, after page.${first}`, async ({ project }) => {
        const address = `http://127.0.0.1:${await freePort()}/orders`;
        project.write({
          'a.spec.ts': `import { test, expect } from '@playwright/test';
const SHOP = '<a href="${address}">Orders</a>';
test('shows the orders', async ({ page }) => {
  await page.${first};
  await page.getByText('Orders').click();
  await expect(page.getByText('Your orders')).toBeVisible({ timeout: 300 });
});`,
        });
        const { stdout } = await project.check();
        expect(stdout).toContain(`The page then: ${address} did not load: net::ERR_CONNECTION_REFUSED\n`);
        // Node does not know the lines of its steps.
        expect(stdout).toContain(runtime ? "\n      getByText('Orders').click() asked for it\n" : "\n      page.getByText('Orders').click() asked for it, at a.spec.ts:5\n");
        expect(stdout).not.toContain('chrome-error');
        const { unloaded } = JSON.parse(project.read('.everytest/last-run.json')).tests[0].page;
        expect(unloaded).toMatchObject({ url: address, error: 'net::ERR_CONNECTION_REFUSED', step: expect.stringContaining('click()') });
      });
    }

    test('a page that loads after one that did not is told as always', async ({ project }) => {
      project.write({
        'a.spec.ts': `import { test, expect } from '@playwright/test';
test('goes on', async ({ page }) => {
  await page.goto('http://127.0.0.1:${await freePort()}/').catch(() => {});
  await page.goto('data:text/html,<title>Shop</title><h1>Orders</h1>');
  await expect(page.getByText('Paid')).toBeVisible({ timeout: 300 });
});`,
      });
      const { stdout } = await project.check();
      expect(stdout).toContain('The page then: data:text/html,<title>Shop</title><h1>Orders</h1> "Shop"\n');
      expect(stdout).not.toContain('did not load');
    });
  });
}
