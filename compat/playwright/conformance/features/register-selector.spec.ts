import { expect, selectors, test } from '@playwright/test';

test.describe.configure({ mode: 'serial' });

test('finds elements with an engine of the test', async ({ page }) => {
  await selectors.register('tag', () => ({
    query: (root: any, name: string) => root.querySelector(name),
    queryAll: (root: any, name: string) => [...root.querySelectorAll(name)],
  }));
  await page.setContent('<div><button>one</button></div><button>two</button>');
  await expect(page.locator('tag=button')).toHaveCount(2);
  await expect(page.locator('div >> tag=button')).toHaveText('one');
  await expect(page.locator('tag=button').filter({ hasText: 'two' })).toBeVisible();
});

test('another attribute for test ids', async ({ page }) => {
  selectors.setTestIdAttribute('data-qa');
  await page.setContent('<b data-qa="x">yes</b>');
  await expect(page.getByTestId('x')).toHaveText('yes');
  selectors.setTestIdAttribute('data-testid');
});

test('an engine works where the page allows no eval', async ({ page }) => {
  await page.route('**/*', (route) =>
    route.fulfill({ contentType: 'text/html', headers: { 'content-security-policy': "script-src 'none'" }, body: '<i>strict</i>' }),
  );
  await page.goto('http://strict.test/');
  await expect(page.locator('tag=i')).toHaveText('strict');
});

test('names that cannot be', async ({ page }) => {
  await expect(selectors.register('css', () => ({}))).rejects.toThrow('"css" is a predefined selector engine');
  await expect(selectors.register('a b', () => ({}))).rejects.toThrow('may only contain');
  await expect(page.locator('nope=x').click()).rejects.toThrow('Unknown engine "nope"');
});
