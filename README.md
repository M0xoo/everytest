# EveryTest

A test runner for people and agents, written in Rust. It drives browsers through its own engine and runs existing Playwright
suites unchanged:

```sh
cargo build --release
cd your-project && /path/to/everytest/target/release/everytest check
```

Or paste this into your coding agent, in the project you want to test:

```text
Set up EveryTest from https://github.com/M0xoo/everytest and read its skill. Then run this project's tests with it, or write a first one if there are none.
```

Your agent can also use it as an [MCP server](site/docs/mcp.md), to run tests and to try steps in a page, terminal or app that
stays open:

```sh
claude mcp add everytest -- /path/to/everytest/target/release/everytest mcp
```

## How Playwright tests run

EveryTest translates the TypeScript of a suite and runs it in Rust, without starting Node. What it cannot translate yet still
works:

- A package or a helper file that has nothing to do with Playwright, such as a database client, runs in a Node process next
  to the test, and is called from it one step at a time.
- A test file that uses something of Playwright that is not built in Rust yet runs in Node as a whole.

A run names every file that needed Node, with the line and the reason. `EVERYTEST_RUNTIME=native` makes that an error, and
`EVERYTEST_RUNTIME=node` runs everything in Node.

## Tests of anything

A plugin is a program named `everytest-<name>`, next to `everytest` or on the `PATH`. It speaks JSON over stdin and stdout, and
says what it can do; that becomes the fixture `<name>`, with steps, waiting expectations and failure reports like those of a
page. The option `<name>Options` sets it up.

`terminal` comes with EveryTest and runs command line programs, full-screen ones too:

```ts
import { test, expect } from 'everytest';

test('asks for a name', async ({ terminal }) => {
  await terminal.run('./greet --color');
  await expect(terminal.getByText('Name?')).toBeVisible();
  await terminal.submit('Ada');
  await expect(terminal.getByText('Hello Ada')).toHaveStyle({ color: 'green', bold: true });
  await expect(terminal).toHaveExitCode(0);
});
```

`android` tests apps on Android, on emulators it starts itself or on those that run:

```ts
test.use({ androidOptions: { app: 'build/app-debug.apk' } });

test('keeps the address', async ({ android }) => {
  await android.getByRole('textbox', { name: 'Address' }).fill('me@studio');
  await android.getByRole('button', { name: 'Save' }).tap();
  await android.launch();
  await expect(android.getByText('me@studio')).toBeVisible();
});
```

Every test gets a freshly installed state of the app. `devices: 3` lets three emulators run tests at once, and `ports: [3000]`
makes a server on this computer `localhost` for the app. A real phone is only used when `serial` names it.

`ios` does the same for iPhones and iPads, in simulators, on a Mac with Xcode:

```ts
test.use({ iosOptions: { app: 'build/Shop.app' } });

test('asks before it looks where you are', async ({ ios }) => {
  await ios.getByRole('button', { name: 'Shops nearby' }).tap();
  await ios.getByRole('button', { name: 'Allow Once' }).tap();
});
```

The simulators are its own, named `EveryTest 1` and so on; yours are left alone unless `udid` names one. `device: 'iPad mini'`
chooses another model. Tests need no Xcode project and no test bundle.

`desktop` tests Mac apps. They stay in the background: nobody loses the mouse, the keyboard or the front window, and tests can
use many apps at once. macOS asks once whether your terminal may do that (Privacy & Security › Accessibility).

```ts
test.use({ desktopOptions: { app: 'build/Notes.app' } });

test('writes a note', async ({ desktop }) => {
  await desktop.getByPlaceholder('Title').fill('Buy milk');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByText('Buy milk')).toBeVisible();
  await desktop.menu('Edit', 'Delete All…');
});
```

`database` fills a SQLite database, asks it, and waits for what an app writes to it:

```ts
test.use({ databaseOptions: { file: 'shop.db', fresh: true, setup: ['schema.sql'] } });

test('keeps the order', async ({ page, database }) => {
  await page.getByRole('button', { name: 'Order' }).click();
  await expect(database.table('orders', { customer: 'Ada' })).toContainRow({ total: 20 });
});
```

Without a `file`, every test has a database of its own in memory. `fresh` deletes all that was in the file.

More in `examples/`. `everytest` exports all that `@playwright/test` does; files that import it always run in Rust.

## Fix and carry on

A single test that fails after a second or more is kept where it stopped, with its page, fixtures and servers. Fix the
test or the app and run the same command again: the steps already done are not done again, and once the rest passes the
whole test runs once from the start. That last run is the one that counts.

- When the test was changed, it goes on with the page as it is. When the app was changed, the page is loaded again, with
  what it had stored at that point, and the steps since then are repeated.
- It starts over, and says why, when carrying on could mislead: an earlier step, a hook, or another file of the tests was
  changed, or the test gets no further.
- A kept test cleans up before the next run, after ten minutes, or on `everytest stop`. `--continue never` turns this off,
  and it is off in CI.

## Failures

A failure says what happened and what the page looked like at that moment, so the cause can often be read off without
running anything again:

```
getByRole('button', { name: 'Save the order' }).click(): no element matches

Nothing on the page matches. The closest:
  button "Save order"

Errors in the page:
  Failed to load resource: the server responded with a status of 500 (Internal Server Error) (http://localhost/api/save)

The page then: http://localhost/ "Shop"
  main
    heading "Checkout"
    textbox "Email address" [value "a@b.c"]
    button "Save order"
    button "Pay now" [disabled]
```

The whole page and every step are in `.everytest/last-run.json`. What is typed into password fields is left out of the page.

## Maestro flows

Flows of [Maestro](https://maestro.dev) run unchanged, without Java and without installing an app of ours on the phone:

```sh
everytest check flow.yaml                        # on the Android device that runs
everytest check --platform ios flows/            # in an iPhone simulator
everytest check -e USER=ada --include-tags smoke flows/
```

A flow with `url:` runs in Chromium. `--device` names a phone; `--exclude-tags`, `config.yaml` with its order of flows,
`runFlow`, `repeat`, `retry`, hooks and JavaScript (`evalScript`, `runScript`, `http`, `output`, `faker`) work as in Maestro.
A mistake in a flow is reported with its line before anything runs.

Not supported: the commands that ask Maestro's paid cloud (`assertWithAI`, `assertNoDefectsWithAI`, `extractTextWithAI`) are an
error. `startRecording` records nothing and says so. On the web, commands that only phones know are skipped with a warning.

## Command line

`everytest check` takes what `playwright test` does: `--last-failed`, `--only-changed`, `--shard=2/5`, `--repeat-each`,
`--forbid-only`, `--timeout` and the rest; `everytest check --help` lists them.

`--reporter` takes `list`, `line`, `dot`, `github`, `json` and `junit`, or several at once (`--reporter=list,junit`), and a
config the same with their options. The files are what Playwright writes. Of a test file that Node still has to run, they
leave out annotations and ids.

`video`, `screenshot` and `trace` in `use` leave the same files as in Playwright. The browser encodes videos itself, so there is
nothing else to install, and `trace.zip` opens in Playwright's trace viewer.

## Speed

Every test gets a fresh browser context. For more speed, let tests share one that is reset in between:

```ts
use: { isolate: false } // or for one run: everytest check --isolate false
```

- `crates/protocol`, `crates/plugin-sdk`: what a plugin speaks, and what makes writing one easy
- `crates/engine`, `crates/cli`: scheduling, workers, reports and the background session
- `crates/language`, `crates/playwright`: what tests are translated into, and the translation
- `plugins/chromium`: the browser driver; `plugins/terminal`: programs in a terminal; `plugins/android`, `plugins/ios`: apps on phones; `plugins/desktop`: Mac apps; `plugins/web`: pages for Maestro flows; `plugins/database`: SQLite
- `crates/app-sdk`: finding, touching and checking elements, for plugins that drive apps
- `crates/maestro`: the translation of Maestro flows; `compat/maestro` compares verdicts and times with Maestro's
- `compat/playwright`: our `@playwright/test` for Node; `conformance/` compares its verdicts with Playwright's
- `skills/everytest`: what a coding agent needs to know to use EveryTest
- `bench`: the same suite timed under Playwright, Flashwright and EveryTest
