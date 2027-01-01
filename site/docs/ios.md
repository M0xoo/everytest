---
title: iPhone and iPad apps
description: Test an app in simulators, on a Mac with Xcode.
short: iPhone and iPad
---

## A test

```ts tests/shops.spec.ts
import { test, expect } from 'everytest';

test.use({ iosOptions: { app: 'build/Shop.app', askPermissions: true } });

test('asks before it looks where you are', async ({ ios }) => {
  await ios.getByRole('button', { name: 'Shops nearby' }).tap();
  await ios.getByRole('button', { name: 'Allow Once' }).tap();
});
```

`askPermissions` has the app ask. Without it, the app has all permissions from the start.

You need no Xcode project and no test bundle, only an app built for the simulator.

## Its own simulators

EveryTest makes simulators of its own, named `EveryTest 1 (iPhone 18 Pro)` and so on. They have no window, and Safari shows no tips over a page there. Yours are left alone unless `udid` names one.

## Choose a model

```ts
use: { iosOptions: { app: 'build/Shop.app', device: 'iPad mini' } }
```

## Pictures and videos

```ts
use: { screenshot: 'only-on-failure', video: 'retain-on-failure' }
```

Both work as they do [for the web](/docs/web/#videos-pictures-and-traces): the files are in `test-results`, and reports name them. Videos are MP4. They have the size of the screen.

> Everything an iPhone test can do is on the [plugin page](/plugins/ios/).
