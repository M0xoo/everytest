import { test, expect } from 'everytest';

test.use({ desktopOptions: { app: 'build/Order.exe', args: process.env.RESTLESS ? ['--restless'] : [] } });

test('keys come after the click before them', async ({ desktop }) => {
  test.setTimeout(60_000);
  const customer = desktop.getByRole('textbox', { name: 'Customer' });
  const status = desktop.getByTestId('status');
  const taken: string[] = [];
  let clicks = 0;
  for (let round = 10; round < 25; round++) {
    await customer.fill(`Ada${round}`);
    await customer.press('End');
    const began = Date.now();
    await desktop.getByRole('button', { name: 'Order' }).click();
    clicks += Date.now() - began;
    await desktop.type('x');
    await expect(status).toContainText(`${round}`);
    taken.push((await status.textContent()) ?? '');
  }
  const wrong = taken.filter((text) => text.includes('x'));
  console.log(`COUNT ${taken.length} clicks, ${wrong.length} overtaken, ${clicks} ms`);
  expect(wrong).toEqual([]);
});
