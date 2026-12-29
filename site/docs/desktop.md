---
title: Mac apps
description: Test a desktop app by the names of its buttons, fields and menus.
short: Mac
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

The app you work in stays in front and keeps the keyboard and the mouse. For double clicks, EveryTest uses a function of macOS
that Apple does not document. If a later macOS lacks it, the double click fails and says so.

An Electron app is only started with `shown: true`, because it shows its windows by itself and may take the focus.

Better for an Electron app are [Playwright's own tests of it](/docs/playwright/#electron-apps): they reach the page and the main process, and on a Mac the windows stay invisible.

## Allow it once

macOS asks once whether your terminal may use other apps. Allow it in Privacy & Security › Accessibility.

It works on macOS only, not on Windows or Linux yet. There is a whole project in [examples/desktop](https://github.com/M0xoo/everytest/tree/main/examples/desktop).

> Everything the plugin can do is on the [plugin page](/plugins/desktop/).
