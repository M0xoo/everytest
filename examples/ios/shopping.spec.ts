import { test, expect } from 'everytest';

test('adds something and keeps it', async ({ ios }) => {
  await expect(ios.getByRole('button', { name: 'Add' })).toBeDisabled();
  await ios.getByPlaceholder('What to buy').fill("The crème brûlée isn't here");
  await ios.getByPlaceholder('What to buy').fill('Milk & teh bread. ok');
  await ios.getByRole('button', { name: 'Add' }).tap();
  await expect(ios.getByText('Milk & teh bread. ok')).toBeVisible();
  await expect(ios.getByPlaceholder('What to buy')).toHaveValue('');
  await ios.launch();
  await expect(ios.getByText('Milk & teh bread. ok')).toBeVisible();
});

test('begins with nothing', async ({ ios }) => {
  await expect(ios.getByRole('heading', { name: 'Shopping' })).toBeVisible();
  await expect(ios.getByText('Milk')).toHaveCount(0);
});

test('marks what is urgent', async ({ ios }) => {
  const urgent = ios.getByRole('switch', { name: 'Urgent' });
  await expect(urgent).not.toBeChecked();
  await urgent.tap();
  await expect(urgent).toBeChecked();
  await ios.getByPlaceholder('What to buy').fill('Eggs');
  await ios.getByRole('button', { name: 'Add' }).tap();
  await expect(ios.getByText('Eggs!')).toBeVisible();
});

test('scrolls to what is further down', async ({ ios }) => {
  await ios.getByPlaceholder('What to buy').tap();
  // Lists only have the rows that are near.
  await ios.getByTestId('idea').scrollIntoView();
  await ios.getByTestId('idea').tap();
  await expect(ios.getByTestId('idea')).toBeFocused();
});

test('opens links', async ({ ios }) => {
  await ios.openUrl('shopping://list');
  await expect(ios.getByText('Opened list')).toBeVisible();
});

test('turns and gets dark', async ({ ios }) => {
  const before = await ios.screenshot();
  await ios.setColorScheme('dark');
  await expect.poll(async () => (await ios.screenshot()) === before).toBe(false);
  await ios.setOrientation('landscape');
  await expect(ios.getByRole('heading', { name: 'Shopping' })).toBeVisible();
  await ios.setOrientation('portrait');
  await ios.setColorScheme('light');
});

test.describe('asked for permissions', () => {
  test.use({ iosOptions: { app: 'app/build/Shopping.app', askPermissions: true } });

  test('answers the system', async ({ ios }) => {
    await ios.getByRole('button', { name: 'Shops nearby' }).tap();
    await expect(ios.getByRole('dialog')).toContainText('To find shops.');
    await ios.getByRole('button', { name: 'Allow Once' }).tap();
    await expect(ios.getByRole('heading', { name: 'Shopping' })).toBeVisible();
  });
});
