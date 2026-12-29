---
title: Terminal programs
description: Run a command line program, type into it and check its screen.
short: Terminal
---

## A test

```ts tests/greet.spec.ts
import { test, expect } from 'everytest';

test('asks for a name', async ({ terminal }) => {
  await terminal.run('./greet --color');
  await expect(terminal.getByText('Name?')).toBeVisible();
  await terminal.submit('Ada');
  await expect(terminal.getByText('Hello Ada')).toHaveStyle({ color: 'green', bold: true });
  await expect(terminal).toHaveExitCode(0);
});
```

## Full-screen programs

The terminal has a screen, so editors and menus work too. Press keys by name and look at rows:

```ts
await terminal.run('vim notes.txt');
await terminal.press('i');
await terminal.type('Buy milk');
await terminal.press('Escape');
await expect(terminal.row(0)).toContainText('Buy milk');
```

## All of the output

The screen only has the last lines. `output()` has everything that was printed:

```ts
await terminal.run('seq 1 100');
await terminal.waitForExit();
expect((await terminal.output()).split('\n')).toHaveLength(100);
```

## Pictures and videos

```ts
use: { screenshot: 'only-on-failure', video: 'retain-on-failure' }
```

Both work as they do [for the web](/docs/web/#videos-pictures-and-traces). EveryTest draws them itself, so they need no window and look the same on a server. After `exec`, the picture shows what the command printed.

The video is an animated GIF, `video.gif`. Next to it is `video.cast`, which `asciinema play` runs in your terminal. `terminal.screenshot({ path: 'menu.png' })` takes a picture at any time.

## On Windows

A command given as one text goes to `cmd.exe`, elsewhere to `/bin/sh`. A list starts the program itself, on every system:

```ts
await terminal.run('dir /b & exit 3');
await terminal.run(['powershell', '-NoProfile', '-Command', 'Get-Date']);
```

- `cmd.exe` takes a single line. Join commands with `&&`.
- Scripts that end in `.cmd` or `.bat`, such as `npm`, need the shell: write `run('npm test')`, not a list.
- Windows has no signals. `kill()` ends the program and all that it started, with exit code 143. `press('Control+c')` interrupts it.
- PowerShell forgets what is typed between `Control+c` and its next prompt. Wait for the prompt first.

> Everything a terminal can do is on the [plugin page](/plugins/terminal/).
