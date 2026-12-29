import { expect, test } from '@playwright/test';
import { ConfigurationPage } from '../e2e/page-models/configuration-page';
import { Navigation } from '../e2e/page-models/navigation';

for (const place of ['before the second cell', 'before the button'])
for (const pause of [0, 20, 40, 60, 80, 100])
test(`amounts of a split, ${pause} ms ${place}`, async ({ browser }) => {
  const page = await browser.newPage();
  await page.goto('/');
  await new ConfigurationPage(page).createTestFile();
  const account = await new Navigation(page).createAccount({ name: 'Probe', offBudget: false, balance: 0 });
  await account.createSingleTransaction({ debit: '100.00' });
  await page.evaluate(() => {
    const seen: string[] = ((window as any).seen = []);
    const start = performance.now();
    const say = (what: string) => seen.push(`${Math.round(performance.now() - start)} ${what}`);
    const name = (node: any) => {
      if (!(node instanceof Element)) return String(node);
      const holder = node.closest('[data-testid]');
      const all = holder ? [...document.querySelectorAll(`[data-testid="${holder.getAttribute('data-testid')}"]`)] : [];
      return `${node.tagName}${node instanceof HTMLInputElement ? `(${node.value})` : ''} in ${holder?.getAttribute('data-testid')}#${all.indexOf(holder!)}`;
    };
    for (const type of ['focusin', 'focusout', 'input', 'keydown', 'pointerdown', 'pointerup', 'click', 'resize', 'scroll'])
      window.addEventListener(type, (event: any) => say(`${type} ${event.key ?? ''} ${name(event.target)}${type === 'pointerdown' ? ` at ${event.clientX},${event.clientY}` : ''}`), true);
    let before = '';
    const look = () => {
      const now = [...document.querySelectorAll('[data-testid="transaction-table"] [data-testid="debit"]')].map((cell) => `${cell.getAttribute('title')}${cell.querySelector('input') ? '*' : ''}`).join(' ');
      if (now !== before) say(`amounts ${(before = now)}`);
    };
    new MutationObserver(look).observe(document.body, { childList: true, subtree: true, attributes: true });
    const frame = () => (say('frame'), requestAnimationFrame(frame));
    requestAnimationFrame(frame);
  });
  const { category } = account.getNthTransaction(0);
  await category.click();
  await page.getByTestId('split-transaction-button').click();
  const amounts = account.transactionTableRow.getByTestId('debit');
  for (const [index, amount] of ['10.00', '30.00'].entries()) {
    if (index === 1 && place === 'before the second cell' && pause) await new Promise((done) => setTimeout(done, pause));
    const cell = amounts.nth(index + 1);
    await cell.click();
    const input = cell.getByRole('textbox');
    await input.fill(amount);
    await input.press('Tab');
  }
  if (place === 'before the button' && pause) await new Promise((done) => setTimeout(done, pause));
  await page.getByTestId('distribute-split-button').click();
  await page.waitForTimeout(1500);
  const titles = await amounts.evaluateAll((cells) => cells.map((cell) => cell.getAttribute('title')));
  const seen: string[] = await page.evaluate(() => (window as any).seen);
  let frames = 0;
  const short = seen.flatMap((line) => (/ frame$/.test(line) ? (frames++, []) : [`${frames ? `(${frames} frames) ` : ''}${line}`].map((text) => ((frames = 0), text))));
  const isRight = titles.join(' ') === '100.00 25.00 75.00';
  console.log(`PROBE ${pause} ms ${place}: ${titles.join(' ')}${isRight ? '' : `\n${short.slice(0, 160).join('\n')}\nPROBE end`}`);
  expect(titles).toEqual(['100.00', '25.00', '75.00']);
});
