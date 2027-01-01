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
- **Files of the project:** without a `baseUrl`, `cy.visit('page.html')` opens a file.

More comes with it:

- **[Carry on](/docs/carry-on/):** a test that failed waits at its last command. Fix the test or the app, and the next run goes on from there.
- **[Agents](/docs/mcp/):** a coding agent tries `cy` commands in a page that stays open, and reads the page as text.
- **Secrets:** variables with names such as `password` or `token`, and what is typed into a password field, are hidden in reports.

## What we compared

| What | Same result | Same effect |
|---|---|---|
| Our own suite, Cypress 16.7.0 | 955 of 957 tests | 40 of 41 commands |
| Our own suite, Cypress 15.21.2 | 959 of 961 tests | 40 of 42 commands |
| Our own suite, Cypress 13.17.0 | 956 of 959 tests | 40 of 41 commands |
| The same on Windows, Cypress 16.7.0 | 990 of 993 tests | 40 of 41 commands |
| A payments app, Cypress 16.7.0 | 119 of 119 tests | 90 of 91 pages |
| A parts library, Cypress 14.5.4 | 521 of 521 tests | 96 of 101 pages |
| An editor, Cypress 16.4.0 | 120 of 120 tests | all 165 requests |

Each pair ran on one machine, with Ubuntu 24.04 where nothing else is said, in December 2026 and January 2027: [our suite](https://github.com/M0xoo/everytest/actions/runs/53028326507), [on Windows](https://github.com/M0xoo/everytest/actions/runs/53078966175), [the payments app](https://github.com/M0xoo/everytest/actions/runs/52921137867), [the parts library](https://github.com/M0xoo/everytest/actions/runs/52848848835) and [the editor](https://github.com/M0xoo/everytest/actions/runs/52962479046). Our suite runs again on every change.

- **Same result:** passed, failed or left out, as Cypress says.
- **Same effect:** for a command, what a server and the page saw of it, once and twice. For a page, the events it got, in their order. For the editor, what its server was asked.
- **Different:** `cy.screenshot` takes its picture without resizing or scrolling the page, which Cypress does. Behind a suite whose `beforeEach` fails, Cypress passes one test that fails in Cypress too when it runs alone. Every difference is in [known.json](https://github.com/M0xoo/everytest/blob/main/compat/cypress/conformance/known.json) with its reason.

## What does not run yet

- **Component tests:** `everytest check --component` runs those of React 18 and newer and of Vue 3 with the Vite or the webpack 5 that your project has installed, or with a `devServer` function of your own, and those of Next.js 14 to 16. With Cypress 13 they may also use React 17 or Create React App. Those with an older React, Vue or Next.js, with Angular or with Svelte are an error. With Vite or webpack a test that failed is [carried on](/docs/carry-on/) next to the component that is there; when the component itself changed, or with a server of your own, it starts over.
- **Browsers:** only Chrome and Chromium. Edge, Firefox and WebKit are an error.
- **`cy.prompt`:** an error with its line. In Cypress it needs a [Cypress Cloud account](https://docs.cypress.io/cloud/features/cypress-ai-features).
- **Reporters that come with Cypress:** of `dot`, `json`, `junit` and the like in the config nothing is used. EveryTest prints its own list, and `--reporter junit` writes its own file. See [what there is](/docs/reports/). A reporter of your project or from npm runs as it is.
- **Cypress Cloud:** nothing is recorded there. A run with `--record`, `--key`, `--parallel`, `--group`, `--tag`, `--ci-build-id` or `--auto-cancel-after-failures` goes on and says so. `--shard 1/4` gives each machine a part.
- **Other options:** `--port` and `--runner-ui` do nothing, and the run says so. `--no-exit` is an error.
- **Plugins that print the log:** `log:added` and `log:changed` tell of commands and assertions, but not of page loads, of the page's own requests or of what is inside `cy.session`.
- **Carrying on:** a test starts over when one of its callbacks changes the page itself, or when it is inside `cy.origin`.

## Go further

A test in TypeScript can also use a [terminal](/docs/terminal/), an app or a [database](/docs/database/) next to the page. See [web pages](/docs/web/).
