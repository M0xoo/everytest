import { test, expect } from 'everytest';

for (let note = 1; note <= 6; note++) {
  test(`writes note ${note}`, async ({ desktop }) => {
    await desktop.getByTestId('title').type(`Note ${note}`);
    await desktop.getByRole('checkbox', { name: 'Pinned' }).click();
    await desktop.getByRole('button', { name: 'Add' }).click();
    // An app writes some of it down only after what it was asked for, and ends with the test.
    await new Promise((done) => setTimeout(done, 300));
    await expect(desktop.getByTestId('summary')).toBeVisible();
  });
}
