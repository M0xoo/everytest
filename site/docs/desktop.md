---
title: Mac apps
description: Test a desktop app in the background, while you go on working.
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

Apps stay in the background: nobody loses the mouse, the keyboard or the front window, and tests can use many apps at once.

## Allow it once

macOS asks once whether your terminal may use other apps. Allow it in Privacy & Security › Accessibility.

There is a whole project in [examples/desktop](https://github.com/M0xoo/everytest/tree/main/examples/desktop).
