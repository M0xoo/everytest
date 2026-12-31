import { expect, test } from '@playwright/test';
import { ConfigurationPage } from '../e2e/page-models/configuration-page';
import { Navigation } from '../e2e/page-models/navigation';

for (const kind of ['plain', 'forced'])
test(`amounts of a split, ${kind}`, async ({ browser }) => {
  const page = await browser.newPage();
  await page.addInitScript(() => {
    const told: [string, number][] = ((window as any).told = []);
    const tell = (what: string) => told.push([what, performance.now()]);
    addEventListener('keydown', (event) => event.key === 'Tab' && tell('Tab'), true);
    addEventListener('pointerdown', () => tell('down'), true);
    addEventListener('input', () => tell('input'), true);
    addEventListener('click', () => tell('click'), true);
    let left = '';
    new MutationObserver(() => {
      const now = document.querySelector('[data-testid=transaction-error]')?.textContent?.match(/[\d.,]+/)?.[0] ?? 'none';
      if (now !== left) tell(`left:${(left = now)}`);
    }).observe(document, { subtree: true, childList: true, characterData: true });
  });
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
  await page.getByTestId('distribute-split-button').click({ force: kind === 'forced' });
  await page.waitForTimeout(1500);
  const titles = await amounts.evaluateAll((cells) => cells.map((cell) => cell.getAttribute('title')));
  const told = await page.evaluate(() => {
    const all: [string, number][] = (window as any).told;
    const tabs = all.filter(([what]) => what === 'Tab');
    const start = tabs[tabs.length - 1][1];
    return all.filter(([, at]) => at > start - 300 && at < start + 400).map(([what, at]) => `${what} ${Math.round(at - start)}`).join(', ');
  });
  console.log(`PROBE ${kind}: ${titles.join(' ')} | ${told}`);
  expect(titles).toEqual(['100.00', '25.00', '75.00']);
});
