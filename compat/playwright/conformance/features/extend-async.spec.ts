import { expect, test } from '@playwright/test';
const more = expect.extend({
  async toHaveAmount(locator: any, expected: number, options?: { timeout?: number }) {
    const name = 'toHaveAmount';
    let pass = true;
    let result: any;
    try {
      await expect(locator).toHaveAttribute('data-amount', String(expected), options);
    } catch (e: any) {
      result = e.matcherResult;
      pass = false;
    }
    return {
      message: () => this.utils.matcherHint(name, undefined, undefined, { isNot: this.isNot }) + 'no',
      pass,
      name,
      expected,
      actual: result?.actual,
    };
  },
});
test('extend-async', async ({ page }) => {
  await page.setContent('<b data-amount=4>x</b>');
  await more(page.locator('b')).toHaveAmount(4);
  await more(page.locator('b')).not.toHaveAmount(5, { timeout: 100 });
});
