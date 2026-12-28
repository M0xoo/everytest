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

## Pictures and videos

```ts
use: { screenshot: 'only-on-failure', video: 'retain-on-failure' }
```

Both work as they do [for the web](/docs/web/#videos-pictures-and-traces): the files are in `test-results`, and reports name them. Videos are MP4. Their longest side has 1280 pixels, unless you ask for another `size`: `video: { mode: 'on', size: { width: 720, height: 1600 } }`.

> Everything an Android test can do is on the [plugin page](/plugins/android/).
