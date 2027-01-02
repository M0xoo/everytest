# Contributing

For a bug or a small fix, open an issue or a pull request. For something larger, open an issue first, so that we agree on what it
should do before you build it. Report security problems [in private](SECURITY.md).

## Build and test

You need [Rust](https://rustup.rs) and, for the comparison with Playwright, [Node](https://nodejs.org) 24.

```sh
cargo build --release
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

The browser tests need a Chromium. This installs Playwright and the build it uses:

```sh
cd compat/playwright/conformance
npm install --ignore-scripts --no-package-lock
npx playwright install --only-shell chromium
```

Then run what can break from your change:

| You changed | Run | In |
|---|---|---|
| How tests run | `node compare.mjs <everytest>`, again with `EVERYTEST_RUNTIME=node` | `compat/playwright/conformance` |
| The Firefox plugin | `npx playwright install firefox`, then `COMPARED_DEVICE='Desktop Firefox' node compare.mjs <everytest>` | `compat/playwright/conformance` |
| A feature of Playwright | `node features.mjs <everytest>` | `compat/playwright/conformance` |
| The command line, reports, carrying on or the MCP server | `node selftest/run.mjs core` | the root |
| The pages of the server | `node selftest/run.mjs pages` | the root |
| A plugin | `everytest check` | its folder in `examples` |
| The site or its docs | `npm ci && npm run build` | `site` |
| Links in Markdown | `node .github/check-links.mjs` | the root |

`<everytest>` is the full path of `target/release/everytest`. [`check.yml`](.github/workflows/check.yml) is all that CI runs.

## Where things are

| Folder | What it has |
|---|---|
| `crates/cli` | The `everytest` command and its MCP server |
| `crates/engine` | Scheduling, workers, reports and the background session |
| `crates/language` | What tests are translated into |
| `crates/playwright` | The translation of Playwright's TypeScript |
| `crates/maestro` | The translation of Maestro's flows |
| `crates/webdriver` | The server that answers Appium's clients |
| `crates/protocol` | What the engine and a plugin say to each other |
| `crates/server` | The server that a team shares, and what the command says to it |
| `crates/plugin-sdk` | Makes a plugin in Rust easy to write |
| `crates/app-sdk` | Finding, touching and checking elements, for plugins that drive apps |
| `crates/web` | What plugins that drive browsers have in common: the script in every page, keys, sockets |
| `plugins` | The browser, the terminal, Android, iOS, desktop apps, databases, Redis, MongoDB, RabbitMQ, Kafka, e-mail and object storage |
| `compat/playwright` | `@playwright/test` for the files that run in Node |
| `compat/playwright/conformance` | The suites that compare EveryTest with Playwright |
| `compat/appium` | Tests that compare EveryTest with Appium |
| `compat/maestro` | Flows that compare EveryTest with Maestro |
| `selftest` | EveryTest, tested with EveryTest |
| `examples` | A small project for each kind of test |
| `bench` | The comparisons with other tools, and the check that no change makes EveryTest slower |
| `site` | The website and the docs |
| `skills/everytest` | What a coding agent needs to know to use EveryTest |

Two files are built and kept here, so that nobody needs an SDK to build EveryTest: `plugins/android/device/device.dex` and
`plugins/ios/device/helper`. Next to each is its source and a `build.sh`. If you change one, build and commit both.

## Write a plugin

A plugin does not have to live here. It is a program named `everytest-<name>` on the `PATH`, in any language:
[the guide](site/docs/write-a-plugin.md) builds one, and [the protocol](site/docs/protocol.md) has every message. In Rust, implement
`Plugin` from `crates/plugin-sdk` and call `serve`; `plugins/terminal` shows a whole one.

## Style

- `cargo fmt` and clippy without warnings decide the format.
- Names say what a thing is. A comment says why, not what, and in plain words.
- An `unsafe` block says why it is sound.
- Errors are for the person who reads them: what happened, where, and what would help.
- A fix comes with a test that fails without it. Behaviour that Playwright has too is compared with Playwright.
- Docs use short sentences and common words. Examples in them have been run.

## Pull requests

Commits are public for good: use the no-reply address from your [GitHub settings](https://github.com/settings/emails) in them.

One change for each. Say what was wrong or missing, and how you checked it. The title names the change on `main`, so make it a
sentence that says what is different now. Add a line to [CHANGELOG.md](CHANGELOG.md) if users will notice.

Your contribution is under the [Apache License 2.0](LICENSE), like the rest.
