import { test, expect } from 'everytest';

test('passes', async ({ terminal }) => {
  await terminal.run("printf '\\033[32mfine\\033[0m'");
  await expect(terminal.getByText('fine')).toBeVisible();
});

test('fails', async ({ terminal }) => {
  await terminal.run("printf '\\033[31mbroken\\033[0m'; sleep 0.3; printf ' twice'");
  await expect(terminal.getByText('fine')).toBeVisible();
});
