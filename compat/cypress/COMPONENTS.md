# Component tests: a proposal

Nothing of this is built. A project that has only component tests stops with "not supported yet", and `cy.mount()` stops its test.

## What projects have

9 of the open source projects that were read configure component tests: 3 with Vue and Vite, 2 with React and Vite, 1 with React
and webpack, 1 with Create React App and webpack, and 2 with a server of their own.

## What it takes

A component test imports files that only the project's own bundler understands: single-file components, styles, aliases, plugins.
Our bundler in `crates/cypress` reads scripts, and should not learn these.

1. **The project's own bundler serves the files.** The Node worker loads the Vite or webpack that the project has installed, with the
   project's config, and starts it as a server on a free port. That is where `component.devServer` points today. EveryTest brings no
   bundler.
2. **The test file runs in the application's frame**, where the component is, with `cy` and `Cypress` from the page around it. The
   server's page is the project's `component-index.html`, then its support file, then the test file.
3. **`mount` for React and Vue is written by us** and answers for `cypress/react` and `cypress/vue`, so that it does not need Cypress to
   be installed. A mount function of the project's own runs as it is.
4. **One server for the whole run.** Vite translates a file once, so later test files do not pay for it again.

## In which order

| Step | Covers | Compared with |
|---|---|---|
| Vite with React | 2 of 9 | the same components in Cypress: result, and what the page got |
| Vite with Vue | 3 more | the same |
| webpack, Create React App | 2 more | the same |
| a server of the project's own | 2 more | the same |

Angular and Svelte appear in none of them. They stop with their name until somebody needs them. Next.js appears in none either,
but it is the project's own webpack once more: `next.mjs` takes the one that Next.js brings, with the config it makes for the browser.

## What could go wrong

- Vite rewrites dependencies on its first run and reloads the page while a test runs. The dependencies of all test files have to be
  known to it before the first test.
- Cypress and EveryTest use the same bundler here, so its share of the time is the same in both. The speed bar has to hold with it.
