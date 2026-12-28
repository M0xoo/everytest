---
title: Android apps
description: Test an app on emulators that EveryTest starts itself.
short: Android
---

## A test

```ts tests/address.spec.ts
import { test, expect } from 'everytest';

test.use({ androidOptions: { app: 'build/app-debug.apk' } });

test('keeps the address', async ({ android }) => {
  await android.getByRole('textbox', { name: 'Address' }).fill('me@studio');
  await android.getByRole('button', { name: 'Save' }).tap();
  await android.launch();
  await expect(android.getByText('me@studio')).toBeVisible();
});
```

Every test gets a freshly installed state of the app.

## Several tests at once

Let three emulators run tests at the same time:

```ts
use: { androidOptions: { app: 'build/app-debug.apk', devices: 3 } }
```

## Reach your own server

`ports` makes a server on your computer `localhost` for the app:

```ts
use: { androidOptions: { app: 'build/app-debug.apk', ports: [3000] } }
```

## Use a real phone

EveryTest never picks a real phone by itself. Name it by its serial number from `adb devices`:

```ts
use: { androidOptions: { app: 'build/app-debug.apk', serial: 'R5CT1234ABC' } }
```

> Everything an Android test can do is on the [plugin page](/plugins/android/).
