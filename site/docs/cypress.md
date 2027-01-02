---
title: Cypress tests
description: Which command to change, what runs, and what does not yet.
---

## Change one command

Where you ran `npx cypress run`, run this, in the folder of your `cypress.config.ts`:

```sh
everytest check
```

The options keep their names, so a script or a CI job only changes its first words:

| Before | Now |
|---|---|
| `npx cypress run` | `everytest check` |
| `npx cypress run --spec "cypress/e2e/cart/*"` | `everytest check --spec "cypress/e2e/cart/*"` |
| `npx cypress run --env stage=test --config retries=2` | `everytest check --env stage=test --config retries=2` |

`cypress run` 16.7.0 has 30 options. These 18 do the same here: `--browser` with Chrome or Chromium, `--config`, `--config-file`, `--e2e`, `--env`, `--expose`, `--headed`, `--headless`, `--help`, `--no-runner-ui`, `--pass-with-no-tests`, `--posix-exit-codes`, `--project`, `--quiet`, `--reporter` with `spec`, `--shard`, `--spec` and `--workers`.

Your tests keep the behaviour of the Cypress they were written for. EveryTest reads its version from your project and knows 13, 14, 15 and 16. With any other version it stops and says so.

## What runs unchanged

The config and the tests stay as they are:

```ts cypress.config.ts
import { defineConfig } from 'cypress';

export default defineConfig({
  e2e: { baseUrl: 'http://localhost:3000', supportFile: false },
});
```

```ts cypress/e2e/cart.cy.ts
it('places an order', () => {
  cy.visit('/cart');
  cy.contains('button', 'Place order').click();
  cy.contains('Order placed').should('be.visible');
});
```

Cypress itself is not started. That covers:

- **Commands:** queries, actions, assertions and retries, with your own commands and aliases.
- **Network:** `cy.intercept` with its matchers and answers, `cy.request`, fixtures and `cy.wait`.
- **Pages:** the clock, stubs and spies, cookies and storage, `cy.session` and `cy.origin`.
- **Node:** `setupNodeEvents`, `cy.task`, `cy.exec`, files, `cypress.env.json` and `CYPRESS_` variables.
- **Plugins that print the log:** `log:added` and `log:changed` tell of commands, assertions, page loads, requests and sessions, with their details.
- **Files of the project:** without a `baseUrl`, `cy.visit('page.html')` opens a file.

More comes with it:

- **[Carry on](/docs/carry-on/):** a test that failed waits at its last command. Fix the test or the app, and the next run goes on from there.
- **[Agents](/docs/mcp/):** a coding agent tries `cy` commands in a page that stays open, and reads the page as text.
- **Secrets:** variables with names such as `password` or `token`, and what is typed into a password field, are hidden in reports.

## What we compared

| What | Same result | Same effect |
|---|---|---|
| Our own suite, Cypress 16.7.0 | 1913 of 1916 tests | 40 of 41 commands |
| Our own suite, Cypress 15.21.2 | 1917 of 1920 tests | 40 of 42 commands |
| Our own suite, Cypress 13.17.0 | 1913 of 1918 tests | 40 of 41 commands |
| The same on Windows, Cypress 16.7.0 | 1913 of 1916 tests | 40 of 41 commands |
| Our component tests, Cypress 16.7.0 | 275 of 275 tests | 5 of 5 commands |
| A payments app, Cypress 16.7.0 | 119 of 119 tests | 90 of 92 pages |
| A parts library, Cypress 14.5.4 | 521 of 521 tests | 96 of 101 pages |
| An editor, Cypress 16.4.0 | 120 of 120 tests | all 165 requests, with a pause behind each test |

Each pair ran on one machine, with Ubuntu 24.04 where nothing else is said, in December 2026 and January 2027: [our suite](https://github.com/M0xoo/everytest/actions/runs/53270264556), [on Windows](https://github.com/M0xoo/everytest/actions/runs/53270264597), [the payments app](https://github.com/M0xoo/everytest/actions/runs/52921137867), [the parts library](https://github.com/M0xoo/everytest/actions/runs/52848848835) and [the editor](https://github.com/M0xoo/everytest/actions/runs/53285055516). Our suite runs again on every change.

- **Same result:** passed, failed or left out, as Cypress says.
- **Same effect:** for a command, what a server and the page saw of it, once and twice. For a page, the events it got, in their order. For the editor, what its server was asked.
- **Different:** `cy.screenshot` takes its picture without resizing or scrolling the page, which Cypress does. Behind a suite whose `beforeEach` fails, Cypress passes one test that fails in Cypress too when it runs alone. Every difference is in [known.json](https://github.com/M0xoo/everytest/blob/main/compat/cypress/conformance/known.json) with its reason.

### How long it takes

| Project | Cypress | EveryTest |
|---|---|---|
| The editor, 120 tests | 100.8 s | 60.5 s |
| The payments app, 119 tests | 100.5 s | 59.8 s |

This is the median of five rounds in turns, for the whole command, in the runs above: on a machine of GitHub with Ubuntu 24.04 and Google Chrome 158. For 50.0 s of the editor's 60.5 s and 37.3 s of the payments app's 59.8 s the app itself works. With faults planted in the apps, 9 tests of the editor and 11 of the payments app failed in both tools.

A test that does not wait for the app can be ahead of it. In 3 of 10 runs of the editor in EveryTest, and in none of Cypress's, one of its 165 requests was missing or refused, and every test passed all the same. We ran the tests where it happens [40 times alone](https://github.com/M0xoo/everytest/actions/runs/53292554608). Three times a request was never sent, as the test ended or opened the next page right after the click. Twice the click came before the editor had loaded what it needs to complete the query. With a wait for each answer all 40 runs sent what Cypress's did.

## What does not run yet

- **Component tests:** `everytest check --component` runs those of React 18 and newer and of Vue 3 with the Vite or the webpack 5 that your project has installed, or with a `devServer` function of your own, and those of Next.js 14 to 16. With Cypress 13 they may also use React 17 or Create React App. Those with an older React, Vue or Next.js, with Angular or with Svelte are an error. With Vite or webpack a test that failed is [carried on](/docs/carry-on/) next to the component that is there; when the component itself changed, or with a server of your own, it starts over.
- **Browsers:** only Chrome and Chromium. Edge, Firefox and WebKit are an error.
- **`cy.prompt`:** an error with its line. In Cypress it needs a [Cypress Cloud account](https://docs.cypress.io/cloud/features/cypress-ai-features).
- **Reporters that come with Cypress:** of `dot`, `json`, `junit` and the like in the config nothing is used. EveryTest prints its own list, and `--reporter junit` writes its own file. See [what there is](/docs/reports/). A reporter of your project or from npm runs as it is.
- **Cypress Cloud:** nothing is recorded there. A run with `--record`, `--key`, `--parallel`, `--group`, `--tag`, `--ci-build-id` or `--auto-cancel-after-failures` goes on and says so. `--shard 1/4` gives each machine a part.
- **Other options:** `--port` and `--runner-ui` do nothing, and the run says so. `--no-exit` is an error.
- **Carrying on:** a test starts over when one of its callbacks changes the page itself, or when it is inside `cy.origin`.

## Go further

A test in TypeScript can also use a [terminal](/docs/terminal/), an app or a [database](/docs/database/) next to the page. See [web pages](/docs/web/).
