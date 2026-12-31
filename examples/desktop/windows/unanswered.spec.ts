import { test, expect } from 'everytest';

// Trial: the app is busy for longer than a click waits. The test has to fail, and the click has to say why.
test.use({ trace: 'on', desktopOptions: { app: 'build/Order.exe', args: ['--restless'] } });

test('clicks what does not answer', async ({ desktop }) => {
  await desktop.getByRole('textbox', { name: 'Customer' }).fill('Ada');
  await desktop.getByRole('textbox', { name: 'Customer' }).press('End');
  await desktop.getByRole('button', { name: 'Order' }).click();
  expect(1).toBe(2);
});
