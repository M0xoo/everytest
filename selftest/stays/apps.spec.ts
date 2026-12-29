import { test, expect } from 'everytest';

// GTK 4 keeps test ids to itself.
const isLinux = process.platform === 'linux';

test.skip(!process.env.EFFECTS, 'check.mjs starts these, next to its bystander');

for (let note = 1; note <= 6; note++) {
  test(`writes note ${note}`, async ({ desktop }) => {
    await (isLinux ? desktop.getByRole('textbox', { name: 'Title' }) : desktop.getByTestId('title')).type(`Note ${note}`);
    await desktop.getByRole('checkbox', { name: 'Pinned' }).click();
    await desktop.getByRole('button', { name: 'Add' }).click();
    // This one needs the mouse, and an app that takes itself for the one in front.
    if (process.env.SHOWN) await desktop.getByTestId('summary').doubleTap();
    // An app writes some of it down only after what it was asked for, and ends with the test.
    await new Promise((done) => setTimeout(done, 300));
    await expect(isLinux ? desktop.getByText('1 notes, yellow, size 12') : desktop.getByTestId('summary')).toBeVisible();
  });
}
