---
title: iPhone and iPad apps
description: Test an app in simulators or on your iPhone, on a Mac with Xcode.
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

`askPermissions` has the app ask. Without it, the app has its permissions from the start, except for notifications: answer that question in the test.

You need no Xcode project and no test bundle, only an app built for the simulator.

## Its own simulators

EveryTest makes simulators of its own, named `EveryTest 1 (iPhone 18 Pro)` and so on. They have no window, and Safari shows no tips over a page there. Yours are left alone unless `udid` names one.

## Use a real iPhone or iPad

EveryTest never picks a real one by itself. Name it as `xcrun devicectl list devices` does, by its name or its identifier, and give it an app that is built and signed for it:

```ts
use: { iosOptions: { app: 'build/Debug-iphoneos/Shop.app', udid: 'Test iPhone' } }
```

It needs iOS 17 or newer, and Xcode on your Mac. The helper that touches the screen is signed by the team that signed your app, so there is nothing else to set. If something is in the way, such as Developer Mode, the error names the next step.

EveryTest agrees when the app asks for a permission. That takes a second or two each time, so give an `expect` that waits for it a longer `timeout`.

EveryTest leaves it as it was, also when a run is killed: the app and the helper are removed, and light or dark mode is put back. An app that was there before is not replaced or emptied. To test that one, use `bundleId`.

These only work in a simulator: setting a permission with `allow()`, `clearKeychain()`, `addMedia()`, `notify()`, `logs()`, and `stop()` for another app.

> **Not tried on a real iPhone yet.** Our tests run all of this on a simulator that stands in for one. The signature, the trust, Developer Mode and the connection by cable or Wi-Fi are written after Apple's documentation and not tested. Nor is that the screen gets dark: a simulator takes that request and stays light.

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
