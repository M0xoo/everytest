---
title: Android apps
description: Test an app on an Android emulator, or on your phone.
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

You need the Android SDK with one virtual device. Every test gets a freshly installed state of the app.

## Which emulator it uses

- An emulator that already runs is used as it is.
- If none runs, EveryTest starts one without a window, and stops it at the end. It leaves the virtual device unchanged.
- `avd` names the virtual device to use:

```ts
use: { androidOptions: { app: 'build/app-debug.apk', avd: 'Pixel_9' } }
```

## Several tests at once

Let up to three emulators run tests at the same time, those that already run included:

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

Over Wi-Fi, name it by its address, as wireless debugging shows it. EveryTest connects to it:

```ts
use: { androidOptions: { app: 'build/app-debug.apk', serial: '192.168.1.20:5555' } }
```

On Android 11 and newer, pair it once with `adb pair` first.

On the command line, `everytest check --device R5CT1234ABC` does the same for one run. Name several to run tests side by side: `serial: ['R5CT1234ABC', '192.168.1.20:5555']`, or `--device` with commas between them.

EveryTest leaves the phone as it was, also when a run is killed: the app and the helper are removed, and its settings are put back. A minute after the last test is early enough for that, so that the next run can start fast.

- An app that was there before is not replaced, emptied or given permissions. To test that one, use `package` with `keepData: true`.
- Its screen stays on while tests run. A phone with a PIN has to be unlocked before.
- `logs()` has only what your app logged.
- `setOffline()` needs a cable: over Wi-Fi it would cut off the test itself.

> **Not tried on a real phone yet.** All of this is tested on an emulator that EveryTest reaches over the network and treats as a real phone. What phones of single makers do differently, a cable that is pulled out in the middle of a run, and wireless debugging of a real phone are not tested yet.

## Use another tool beside it

Android lets one tool at a time read the screen and touch it. A session lets go of the emulator or phone two seconds after its last test, so that another tool or `everytest check --no-session` can use it. `everytest check --no-session` waits for that, but a tool that starts sooner and does not wait itself fails. If a test still has it, the error names the folder of that run. `everytest stop` in that folder ends its session.

Animations and the dialogs for apps that crash or hang stay off until the session ends. Then they are set back to what they were.

## Pictures and videos

```ts
use: { screenshot: 'only-on-failure', video: 'retain-on-failure' }
```

Both work as they do [for the web](/docs/web/#videos-pictures-and-traces): the files are in `test-results`, and reports name them. Videos are MP4. Their longest side has 1280 pixels, unless you ask for another `size`: `video: { mode: 'on', size: { width: 720, height: 1600 } }`.

> Everything an Android test can do is on the [plugin page](/plugins/android/).
