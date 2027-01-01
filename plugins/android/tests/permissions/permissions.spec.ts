import { test, expect } from 'everytest';

const app = 'app/build/asks.apk';

test('has all permissions', async ({ android }) => {
  await expect(android.getByText('Camera yes, place yes')).toBeVisible();
});

test('has them once it is emptied', async ({ android }) => {
  await android.launch({ clear: true });
  await expect(android.getByText('Camera yes, place yes')).toBeVisible();
});

test.describe('asked for permissions', () => {
  test.use({ androidOptions: { app, askPermissions: true } });

  test('has none', async ({ android }) => {
    await expect(android.getByText('Camera no, place no')).toBeVisible();
  });
});

for (const options of [{ keepData: true }, { waits: true }]) {
  test.describe(`with ${Object.keys(options)}`, () => {
    test.use({ androidOptions: { app, ...options } });

    test('has all after one that had none', async ({ android }) => {
      await android.launch();
      await expect(android.getByText('Camera yes, place yes')).toBeVisible();
    });

    test.describe('and asked', () => {
      test.use({ androidOptions: { app, askPermissions: true } });

      test('has none', async ({ android }) => {
        await expect(android.getByText('Camera no, place no')).toBeVisible();
      });
    });
  });
}
