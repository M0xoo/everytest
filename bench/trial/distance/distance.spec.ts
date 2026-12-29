import { expect, test } from 'everytest';

test('swipes', async ({ android }) => {
  await expect(android.getByText('Network & internet', { exact: true })).toBeVisible();
  for (const direction of ['up', 'up', 'down', 'up', 'down'] as const) {
    await new Promise((resolve) => setTimeout(resolve, 1000));
    await expect(android.getByText('nowhere')).toBeHidden(); // a look at rest
    await android.getByRole('list').first().swipe(direction);
    await expect(android.getByText('nowhere')).toBeHidden(); // a look at once
  }
  await new Promise((resolve) => setTimeout(resolve, 1000));
  await expect(android.getByText('nowhere')).toBeHidden();
});

test('bare', async ({ android }) => {
  await expect(android.getByText('Network & internet', { exact: true })).toBeVisible();
  await new Promise((resolve) => setTimeout(resolve, 1000));
  console.log(await android.outline());
  await android.swipe('up');
  await new Promise((resolve) => setTimeout(resolve, 1000));
  await expect(android.getByText('nowhere')).toBeHidden();
});
