import { expect, test } from '@playwright/test';
import { ConfigurationPage } from '../e2e/page-models/configuration-page';
import { Navigation } from '../e2e/page-models/navigation';

for (const pause of [0, 10, 20, 30, 40, 50, 60, 70, 80, 100, 120, 160])
test(`amounts of a split, ${pause} ms`, async ({ browser }) => {
  const page = await browser.newPage();
  await page.goto('/');
  await new ConfigurationPage(page).createTestFile();
  const account = await new Navigation(page).createAccount({ name: 'Probe', offBudget: false, balance: 0 });
  await account.createSingleTransaction({ debit: '100.00' });
  const { category } = account.getNthTransaction(0);
  await category.click();
  await page.getByTestId('split-transaction-button').click();
  const amounts = account.transactionTableRow.getByTestId('debit');
  for (const [index, amount] of ['10.00', '30.00'].entries()) {
    const cell = amounts.nth(index + 1);
    await cell.click();
    const input = cell.getByRole('textbox');
    await input.fill(amount);
    await input.press('Tab');
  }
  await page.getByTestId('distribute-split-button').waitFor();
  if (pause) await new Promise((done) => setTimeout(done, pause));
  await page.getByTestId('distribute-split-button').click({ force: true });
  await page.waitForTimeout(1500);
  const titles = await amounts.evaluateAll((cells) => cells.map((cell) => cell.getAttribute('title')));
  console.log(`PROBE ${pause} ms: ${titles.join(' ')}`);
  expect(titles).toEqual(['100.00', '25.00', '75.00']);
});
