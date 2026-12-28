# EveryTest

A test runner for people and agents, written in Rust. It drives browsers through its own engine and runs existing Playwright
suites unchanged:

```sh
cargo build --release
cd your-project && /path/to/everytest/target/release/everytest check
```

Every test gets a fresh browser context. For more speed, let tests share one that is reset in between:

```ts
use: { isolate: false } // or for one run: everytest check --isolate false
```

- `crates/protocol`, `crates/plugin-sdk`: what a plugin speaks, and what makes writing one easy
- `crates/engine`, `crates/cli`: scheduling, workers, reports and the background session
- `plugins/chromium`: the browser driver
- `compat/playwright`: our `@playwright/test`; `conformance/` compares its verdicts with Playwright's
- `bench`: the same suite timed under Playwright, Flashwright and EveryTest
