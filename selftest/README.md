# EveryTest, tested with EveryTest

```sh
cargo build --release
node selftest/run.mjs              # all parts but studio, which needs a Mac and its app, and services, which need servers and clients
node selftest/run.mjs core         # one of them
node selftest/run.mjs core -- -g mcp   # with options of `everytest check`
node selftest/run.mjs --but core   # all but this one
```

Two builds take part. They are never the same file, as a broken build must not judge itself.

| | What it does | Where it comes from |
|---|---|---|
| The runner | Runs the specs and judges | `EVERYTEST_RUNNER`, or the commit in `selftest/runner`, which is built once into `target/selftest` |
| The build under test | Is started by the specs, as a user starts it | `EVERYTEST_UNDER_TEST`, or `target/release/everytest` |

Put a newer commit of `main` into `selftest/runner` when a spec needs something that the runner does not have yet.

## A part

A part is a folder with an `everytest.config.ts` and its `*.spec.ts`. `run.mjs` finds it by its config, so there is no list to add it
to. In every part:

- `EVERYTEST_UNDER_TEST` is the absolute path of `everytest`, with its plugins next to it. A spec never falls back to another build.
- `outputDir` is `.everytest/results`, which git ignores.
- Ports are free ones, from `freePort()`. Other runs may be going on.
- What this computer cannot do is skipped with `test.skip()` and a reason.
- `install` tries a packed release, which [scripts/release](../scripts/release/README.md) makes. Without one it is skipped, or fails if you
  name it: `run.mjs install`.
- `windows` runs the command that a failure prints in PowerShell and cmd: `node --test selftest/windows/command.mjs`, on Windows only.

[`project.ts`](project.ts) has a `project` fixture: a folder of its own for every test, with a cache of its own, so that sessions and
`everytest stop` touch nobody else's.

```ts
import { expect, test } from '../project';

test('says which test failed', async ({ project }) => {
  project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('one', () => { throw new Error('no'); });\n" });
  const { stdout, exitCode } = await project.check();
  expect(stdout).toContain('1 failed');
  expect(exitCode).toBe(1);
});
```

## How a page looks

`audit(page)` in [`audit.ts`](audit.ts) says what is broken on the page that is open: text that sticks out of its card or is cut
off, things on top of each other, controls that cannot be reached, focus that is not seen, too little contrast. The part `looks`
asks it about the HTML report, the pages of the server, the site and the guide in four widths, light and dark, and with text at
200 %. A new page goes there with the hardest things it can be given, those in `looks/words.ts`; a new rule gets two pages in
`looks/rules.spec.ts`, one with the fault and one that is fine.

## A new spec

It has to be able to fail. Plant the bug it looks for in a copy of the code, and see it fail before you trust it.

What `core/options.spec.ts` and `core/reporters.spec.ts` expect was recorded from Playwright. To record it again:

```sh
cd selftest/core
RECORD_WITH=/path/to/node_modules EVERYTEST_UNDER_TEST=/path/to/one/everytest /path/to/another/everytest check options reporters -u all
```
