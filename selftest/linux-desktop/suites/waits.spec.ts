import { test, expect } from 'everytest';

test('waits for good', async ({ desktop }) => {
  await expect(desktop.getByText('Never')).toBeVisible({ timeout: 60_000 });
});
