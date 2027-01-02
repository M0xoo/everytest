---
title: Mac, Windows and Linux apps
description: Test a desktop app by the names of its buttons, fields and menus.
short: Desktop
---

## A test

```ts tests/notes.spec.ts
import { test, expect } from 'everytest';

test.use({ desktopOptions: { app: 'build/Notes.app' } });

test('writes a note', async ({ desktop }) => {
  await desktop.getByPlaceholder('Title').fill('Buy milk');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByText('Buy milk')).toBeVisible();
  await desktop.menu('Edit', 'Delete All…');
});
```

EveryTest starts your app hidden, and uses it through what it tells assistive technology. On a Mac, a menu that a button opens is still on the screen for a moment.

On a Mac and on Windows, several apps can be tested at once while you keep working: the mouse, the keyboard and the window in front stay yours.

On a Mac, it is tested on macOS 15 with SwiftUI, AppKit and Tauri. In a web page on a Mac, what a `<select>` opens is a menu: its choices have the role `menuitem`, not `option`.

## Menus and shortcuts

```ts
await desktop.menu('Edit', 'Delete All…');
await desktop.press('Meta+a');
```

`menu` names the way through the menu bar.

## Web pages in an app

macOS only draws a web page in an app while some of its window can be seen. Otherwise animations stand still, smooth scrolling does not move, and timers come once a second.

- An app that comes to the front by itself and has a page, such as one made with Tauri, stays on the screen behind yours instead of being hidden again.
- An app that stays hidden needs `shown: true` if its page animates something that the test waits for.
- In both cases, leave a part of its window uncovered by yours.

## Double clicks and drag and drop

macOS keeps double clicks, dragging, context menus and file panels from apps that are hidden. For those, show the windows:

```ts
test.use({ desktopOptions: { app: 'build/Notes.app', shown: true } });
```

The app you work in keeps the keyboard and the mouse, in both modes. macOS lets an app come to the front as it starts, and many do:
EveryTest then puts yours back in front and hides the other one again, unless it is `shown` or has a web page. Until then its window may flash up, mostly for less than a quarter of a second.
You can bring an app that is `shown` to the front yourself two seconds after it started.

For double clicks, EveryTest uses a function of macOS that Apple does not document. If a later macOS lacks it, the double click fails and says so.

When an app that you test crashes, EveryTest tells the signal and where in the app it was. macOS does not hear of that crash, so it shows no dialog and writes no report. Apps that you start yourself crash as always.

An Electron app is only started with `shown: true`, because it shows its windows by itself and may take the focus.

Better for an Electron app are [Playwright's own tests of it](/docs/playwright/#electron-apps): they reach the page and the main process, and on a Mac the windows stay invisible.

## Pictures and videos

```ts
use: { screenshot: 'only-on-failure', video: 'retain-on-failure' }
```

Both work as they do [for the web](/docs/web/#videos-pictures-and-traces): the files are in `test-results`, and reports name them. Videos are WebM, with up to ten pictures a second. On a Mac and on Windows they show the window in front, on a Mac with its sheet, and on Linux the whole display of the app. They go on when a test stops the app and starts it again.

To film a part of a test, into `videos/adding.webm` next to your config:

```ts
await desktop.startRecording();
await desktop.getByRole('button', { name: 'Add' }).click();
await desktop.stopRecording({ path: 'videos/adding' });
```

## On Windows

Name the program, and nothing else changes:

```ts
test.use({ desktopOptions: { app: 'build/Notes.exe' } });
```

The apps run on a desktop of their own that nobody sees, so there is no `shown`, and double clicks, dragging and context menus work without it. What an app drags for other apps to take cannot be dropped, and shortcuts with the Windows key are refused. Somebody has to be signed in: a service or an SSH session has no desktop.

An app that shows its pages with WebView2, such as one made with Tauri, gets the rights of a normal user, also where the tests have those of an administrator. Its browser would not start on that desktop otherwise. What the browser keeps, such as cookies, is not that of the app you use yourself: tests that run side by side each have their own, empty at the start of a run. Set `WEBVIEW2_USER_DATA_FOLDER` in `env` to choose the folder.

It is tested on Windows Server 2025, with Windows Forms, WPF, Notepad and Tauri. Other kinds of apps are not tested yet.

## On Linux

Name the program, and nothing else changes:

```ts
test.use({ desktopOptions: { app: 'build/notes' } });
```

Every app gets a display that nobody sees, with a mouse, a keyboard, a clipboard and a D-Bus session of its own. So there is no `shown`, it works on a server without a screen, and double clicks, dragging, context menus and file dialogs work.

The display speaks X11. For Wayland:

```ts
test.use({ desktopOptions: { app: 'build/notes', display: 'wayland' } });
```

It needs a few packages, of which Sway is only for Wayland. On Ubuntu:

```sh
sudo apt install xvfb dbus-daemon at-spi2-core sway
```

It is tested on Ubuntu 24.04, on both kinds of display, with GTK 3, GTK 4, Qt 6 and Tauri. What to know about them:

- An app has to tell assistive technology what it shows, as these toolkits do. If it does not, the test says so.
- `getByTestId` finds the accessible id of GTK 3. GTK 4 passes none on, and neither does the Qt 6.4 of Ubuntu 24.04.
- On Wayland, GTK does not say where its context menus and lists are. Their entries are chosen the way a screen reader does it, not with the mouse.

## Allow it once on a Mac

macOS asks once whether your terminal may use other apps. Allow it in Privacy & Security › Accessibility.

For videos, also allow it in Privacy & Security › Screen Recording. EveryTest does not open that question by itself: without the permission, the video fails and says so.

There is a whole project in [examples/desktop](https://github.com/M0xoo/everytest/tree/main/examples/desktop).

> Everything the plugin can do is on the [plugin page](/plugins/desktop/).
