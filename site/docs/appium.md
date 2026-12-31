---
title: Appium tests
description: Run the Android tests you wrote for Appium, in any language, by starting another server.
---

## Change one command

Your tests talk to a server. Start this one instead of `appium`, on the same port, and leave the tests alone:

```sh
everytest appium
```

| Before | Now |
|---|---|
| `appium` | `everytest appium` |
| `appium --port 4800` | `everytest appium --port 4800` |
| `appium`, and in another terminal `pytest` | `everytest appium -- pytest` |

The last one starts the server, runs your tests and stops the server. Your own runner stays, whatever it is. `--devices 3` lets three sessions run at once, each on an emulator of its own.

## What runs unchanged

The test stays as it is, with the client it was written with:

```py test_cart.py
from appium import webdriver
from appium.options.android import UiAutomator2Options
from appium.webdriver.common.appiumby import AppiumBy

options = UiAutomator2Options().load_capabilities({"appium:app": "/apps/shop.apk"})
driver = webdriver.Remote("http://127.0.0.1:4723", options=options)

driver.find_element(AppiumBy.ACCESSIBILITY_ID, "Place order").click()
assert driver.find_element(AppiumBy.ID, "org.example.shop:id/status").text == "Order placed"
driver.quit()
```

- **Finding:** ids, accessibility ids, class names, XPath, predicate strings, class chains, and `UiSelector` with `UiScrollable`.
- **Doing:** taps, typing, keys, swipes, scrolls, pointer actions, alerts, the clipboard, files, links and rotation.
- **The app and the phone:** install, start, stop, reset, permissions, network, location, fingerprint, notifications, an image for the camera of an emulator, the log and recordings of the screen.
- **Web views:** switching to them, CSS selectors, scripts, links and forms. There is no chromedriver to match with their version.
- **Waiting:** as with Appium, an answer waits until the screen has been quiet for half a second. `waitForIdleTimeout` changes that.

## What we compared

| What | Same result | Same effect |
|---|---|---|
| Commands that change something | 73 of 73 | 72 of 73 |
| Commands in web views that change something | 16 of 16 | 16 of 16 |
| A finger on the sensor, known and unknown | 2 of 2 | 2 of 2 |
| Commands that have to leave the app alone | 2 of 2 | 2 of 2 |
| Reading the screen, the phone and web views, and tests that have to fail | 203 of 203 | nothing to change |

Appium 4.1.0 with its UiAutomator2 driver 10.13.0, both servers driven by Appium's Python client 5.2.4, on one Android 14 emulator on GitHub's Ubuntu 24.04, on 31 December 2026: [the run](https://github.com/M0xoo/everytest/actions/runs/52885513111). Clients in other languages send the same requests, but were not compared.

- **Same result:** a test passes with both or fails with both, and what the server answered is the same.
- **Same effect:** the log of the app, its files and permissions, what is in front, the rotation, the keyboard and the network are the same afterwards, read with `adb` and not through the server. Each command runs twice, and a server that says "done" and does nothing is caught.
- **Left out:** with `mobile: type`, Appium's Shift and its text reach the app in any order, so we do not compare which came first. And in the switch of keyboards Android now and then loses the usual one. EveryTest brings it back; with Appium we do not count that as a difference.
- **The one that differs:** after `mobile: scrollGesture`, Appium's list rolls on by up to seven rows, by chance. With EveryTest it stays where the finger left it, each time. A test that scrolls a fixed number of times this way gets less far, so scroll until the element is there.

We also counted the calls in the tests of 35 open source projects. Of the 67 different ones, 66 are proven this way, all but `mobile: scrollGesture`, and 32 of the projects use no other. We have not run those projects themselves yet.

## What does not run yet

- **iPhones:** a session for `iOS` is refused. So are Macs, Windows and browsers.
- **In web views:** frames, pointer actions, files and setting cookies are an error with their name. Dialogs that JavaScript opens are not handled.
- **Commands we do not know:** the answer is `unknown command` with its name.
- **Notifications from before:** `mobile: getNotifications` knows those that were dismissed only from its first call on.
- **An image for the camera:** when `injectedImageProperties` changes and the emulator already runs, the session is refused until you start the emulator again. Appium starts it again itself.
- **Capabilities that would change the test:** the session is refused, and says which ones.
- **Other drivers and plugins of Appium:** Espresso, Flutter and the search by image run inside of Appium, so they cannot run here.

### What stays on the phone

The first `mobile: type`, `mobile: performEditorAction` or `mobile: getNotifications` installs a small app, `org.everytest.companion`. It is the keyboard for that one command, and may read notifications from the first `mobile: getNotifications` on. It only answers the computer that the phone is connected to. `adb uninstall org.everytest.companion` removes it.

## Go further

A test in TypeScript can also use a [web page](/docs/web/), a [terminal](/docs/terminal/) or a [database](/docs/database/) next to the phone. See [Android apps](/docs/android/).
