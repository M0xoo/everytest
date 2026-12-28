# EveryTest

A test runner for people and agents, written in Rust. It drives browsers through its own engine and runs existing Playwright
suites unchanged:

```sh
cargo build --release
cd your-project && /path/to/everytest/target/release/everytest check
```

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

## Speed

Every test gets a fresh browser context. For more speed, let tests share one that is reset in between:

```ts
use: { isolate: false } // or for one run: everytest check --isolate false
```

- `crates/protocol`, `crates/plugin-sdk`: what a plugin speaks, and what makes writing one easy
- `crates/engine`, `crates/cli`: scheduling, workers, reports and the background session
- `plugins/chromium`: the browser driver
- `compat/playwright`: our `@playwright/test`; `conformance/` compares its verdicts with Playwright's
- `bench`: the same suite timed under Playwright, Flashwright and EveryTest
