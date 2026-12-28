import { expect, test } from 'everytest';

test('adds an item', async ({ ios }) => {
  await ios.getByPlaceholder('What to buy').fill('Milk');
  await ios.getByRole('button', { name: 'Add' }).tap();
  await expect(ios.getByText('Milk')).toBeVisible();
  await expect(ios.getByRole('button', { name: 'Add' })).toBeDisabled();
});

test('keeps an item after a restart', async ({ ios }) => {
  await ios.getByPlaceholder('What to buy').fill('Bread');
  await ios.getByRole('button', { name: 'Add' }).tap();
  await expect(ios.getByText('Bread')).toBeVisible();
  await ios.launch();
  await expect(ios.getByText('Bread')).toBeVisible();
});

test('marks an item as urgent', async ({ ios }) => {
  await ios.getByRole('button', { name: 'Urgent', exact: true }).tap();
  await expect(ios.getByRole('button', { name: 'Not urgent' })).toBeVisible();
  await ios.getByPlaceholder('What to buy').fill('Eggs');
  await ios.getByRole('button', { name: 'Add' }).tap();
  await expect(ios.getByText('Eggs!')).toBeVisible();
});

test('scrolls to what is further down', async ({ ios }) => {
  await ios.getByRole('button', { name: 'Idea 25' }).scrollIntoView();
  await ios.getByRole('button', { name: 'Idea 25' }).tap();
  await expect(ios.getByText('About idea 25')).toBeVisible();
});

test('comes back from a screen', async ({ ios }) => {
  await ios.getByRole('button', { name: 'Idea 1', exact: true }).tap();
  await expect(ios.getByText('About idea 1')).toBeVisible();
  await ios.getByRole('button', { name: 'Done' }).tap();
  await expect(ios.getByText('About idea 1')).toBeHidden();
});
