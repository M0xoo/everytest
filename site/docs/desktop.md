---
title: Mac and Windows apps
description: Test a desktop app in the background, while you go on working.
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

Apps stay in the background: nobody loses the mouse, the keyboard or the front window, and tests can use many apps at once. On a Mac, a menu that a button opens is still on the screen for a moment.

## Menus and shortcuts

```ts
await desktop.menu('Edit', 'Delete All…');
await desktop.press('Meta+a');
```

`menu` names the way through the menu bar.

## Double clicks and drag and drop

macOS keeps double clicks, dragging, context menus and file panels from apps that are hidden. For those, show the windows:

```ts
test.use({ desktopOptions: { app: 'build/Notes.app', shown: true } });
```

They open behind the window in front, which stays there.

An Electron app is only started with `shown: true`, because it shows its windows by itself and may take the focus.

## On Windows

Name the program, and nothing else changes:

```ts
test.use({ desktopOptions: { app: 'build/Notes.exe' } });
```

The apps run on a desktop of their own that nobody sees, so there is no `shown`, and double clicks, dragging and context menus work without it. What an app drags for other apps to take cannot be dropped, and shortcuts with the Windows key are refused. Somebody has to be signed in: a service or an SSH session has no desktop.

To build only what works on Windows so far:

```sh
cargo build --release -p everytest -p everytest-desktop
```

It is tested on Windows Server 2025, with Windows Forms, WPF and Notepad. Other kinds of apps are not tested yet.

## Allow it once on a Mac

macOS asks once whether your terminal may use other apps. Allow it in Privacy & Security › Accessibility.

It does not work on Linux yet. There is a whole project in [examples/desktop](https://github.com/M0xoo/everytest/tree/main/examples/desktop).

> Everything the plugin can do is on the [plugin page](/plugins/desktop/).
