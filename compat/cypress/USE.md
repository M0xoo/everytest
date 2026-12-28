# What Cypress has, and how much it is used

EveryTest is to run Cypress projects as they are. This is the whole of what that takes, in the order in which it is built.

The numbers were counted on 28 December 2026 in the syntax trees of 44 open source projects that use Cypress today: 357,000 calls of
Cypress's own commands in about 33,600 tests. **Projects** is how many of the 44 use something. **Weight** is its average share of a
project's calls, in percent, so that a project with 7,000 tests counts as much as one with 70. The code was only read.

The projects have Cypress 4 to 16; most have 15. Version 16 changed what some things mean, so a project gets what its own version does.

## Commands

| Command | Projects | Calls | Weight |
|---|---:|---:|---:|
| `get` | 44 | 57,059 | 20.96 |
| `should` | 44 | 71,021 | 20.13 |
| `click` | 43 | 47,490 | 11.72 |
| `contains` | 43 | 14,626 | 6.73 |
| `then` | 44 | 44,266 | 5.71 |
| `wait` | 43 | 17,246 | 3.52 |
| `type` | 43 | 9,588 | 2.93 |
| `visit` | 42 | 7,396 | 2.63 |
| `eq` | 43 | 10,096 | 2.51 |
| `find` | 43 | 6,739 | 2.37 |
| `as` | 43 | 8,383 | 2.36 |
| `intercept` | 39 | 6,633 | 2.00 |
| `log` | 33 | 9,232 | 1.44 |
| `wrap` | 43 | 4,379 | 1.17 |
| `task` | 27 | 2,206 | 1.11 |
| `first` | 42 | 2,425 | 1.03 |
| `within` | 36 | 5,668 | 0.98 |
| `its` | 37 | 2,505 | 0.97 |
| `clear` | 42 | 3,399 | 0.87 |
| `trigger` | 35 | 1,109 | 0.82 |
| `invoke` | 42 | 2,054 | 0.77 |
| `request` | 35 | 2,293 | 0.67 |
| `and` | 36 | 2,944 | 0.66 |
| `location` | 31 | 1,350 | 0.53 |
| `focused` | 21 | 360 | 0.40 |
| `url` | 30 | 1,714 | 0.35 |
| `scrollIntoView` | 30 | 1,659 | 0.33 |
| `window` | 38 | 607 | 0.32 |
| `parent` | 31 | 860 | 0.24 |
| `exec` | 16 | 856 | 0.24 |
| `stub` | 24 | 380 | 0.24 |
| `reload` | 28 | 1,211 | 0.22 |
| `focus` | 24 | 406 | 0.22 |
| `last` | 29 | 733 | 0.19 |
| `each` | 33 | 730 | 0.18 |
| `closest` | 28 | 586 | 0.18 |
| `fixture` | 22 | 580 | 0.16 |
| `blur` | 24 | 427 | 0.15 |
| `check` | 26 | 586 | 0.14 |
| `children` | 25 | 399 | 0.11 |
| `title` | 16 | 464 | 0.10 |
| `select` | 18 | 692 | 0.09 |
| `readFile` | 22 | 235 | 0.09 |
| `viewport` | 23 | 337 | 0.09 |
| `next` | 22 | 154 | 0.09 |
| `document` | 27 | 167 | 0.08 |
| `selectFile` | 21 | 232 | 0.07 |
| `parents` | 21 | 173 | 0.07 |
| `tick` | 12 | 62 | 0.05 |
| `scrollTo` | 18 | 173 | 0.05 |
| `filter` | 20 | 289 | 0.05 |
| `clock` | 14 | 82 | 0.04 |
| `spy` | 15 | 117 | 0.04 |
| `go` | 14 | 257 | 0.04 |
| `env` | 8 | 62 | 0.04 |
| `siblings` | 19 | 157 | 0.04 |
| `uncheck` | 19 | 140 | 0.04 |
| `writeFile` | 14 | 121 | 0.03 |
| `clearLocalStorage` | 14 | 583 | 0.03 |
| `dblclick` | 12 | 37 | 0.03 |
| `screenshot` | 8 | 33 | 0.03 |
| `session` | 13 | 18 | 0.02 |
| `not` | 11 | 27 | 0.02 |
| `clearCookies` | 16 | 150 | 0.02 |
| `origin` | 8 | 30 | 0.02 |
| `submit` | 11 | 82 | 0.02 |
| `setCookie` | 10 | 19 | 0.01 |
| `getCookie` | 8 | 57 | 0.01 |
| `press` | 4 | 62 | 0.01 |
| `shadow` | 2 | 14 | 0.01 |
| `rightclick` | 4 | 9 | 0.01 |
| `getAllCookies` | 3 | 6 | 0.01 |
| `root` | 11 | 24 | 0.01 |
| `getCookies` | 4 | 6 | 0.01 |
| `clearAllLocalStorage` | 3 | 13 | 0.01 |
| `prev` | 5 | 17 | 0.00 |
| `clearAllSessionStorage` | 2 | 2 | 0.00 |
| `clearCookie` | 4 | 11 | 0.00 |
| `clearAllCookies` | 3 | 3 | 0.00 |
| `parentsUntil` | 5 | 6 | 0.00 |
| `getAllLocalStorage` | 2 | 3 | 0.00 |
| `spread` | 1 | 1 | 0.00 |
| `nextUntil` | 1 | 2 | 0.00 |
| `hash` | 1 | 1 | 0.00 |
| `getAllSessionStorage` | 0 | 0 | 0.00 |
| `getByLabelText` | 0 | 0 | 0.00 |
| `getByRole` | 0 | 0 | 0.00 |
| `getByText` | 0 | 0 | 0.00 |
| `hover` | 0 | 0 | 0.00 |
| `nextAll` | 0 | 0 | 0.00 |
| `prevAll` | 0 | 0 | 0.00 |
| `prevUntil` | 0 | 0 | 0.00 |

`pause` and `debug` are for a person who watches. `prompt` has an AI model turn sentences into commands; it needs a Cypress
Cloud account, on any plan, the free one too
([Cypress's documentation](https://docs.cypress.io/cloud/features/cypress-ai-features), read on 29 December 2026). It comes last. `end` went away in 16, like `exec` and `Cypress.env`.

## What is behind the commands

| Part | Projects | What it takes |
|---|---:|---|
| Queue | 44 | Commands wait in line; `then` (44,266 calls) puts what it adds right behind itself; mixing them with returned values is an error |
| Retries | 44 | A chain of queries is asked again from its last action, with all assertions behind it, until it holds or its time is up |
| Assertions | 44 | `should` and `and` with 165 chainers of chai, chai-jquery and sinon-chai, or a function; `expect` and `assert` in the test |
| Own commands | 40 | `Commands.add` (2,991), `overwrite` (18), `addQuery`, `overwriteQuery` (24), with every kind of `prevSubject` |
| Aliases | 43 | For elements (asked again), values, requests, stubs and fixtures, also as `this.name` |
| Actions | 43 | Seen, enabled, still, not covered; the events of a browser in their order; `force` (3,333 with `click`) |
| Requests | 39 | `intercept` with every kind of matcher; answers from an object, a file or a function; `req.reply`, `continue`, `on`, `destroy`; `wait` |
| Errors of the page | 33 | `uncaught:exception` fails the test unless a listener returns false |
| Isolation | 44 | A blank page, no cookies and nothing stored before every test, unless `testIsolation` is off (9) |
| Hooks | 44 | Mocha's, with `only`, `skip`, `context`, `specify`, settings of a test (`retries`, `browser`, `tags`), `this`, `done` |
| Node | 42 | `cypress.config` in every form, `setupNodeEvents`: `task`, `file:preprocessor`, `before:browser:launch`, `after:spec`, `after:run`, `before:run` |
| Settings | 43 | `baseUrl`, `specPattern`, `supportFile`, `env`, `expose`, `retries`, time limits, viewport; `cypress.env.json`, `CYPRESS_*`, `--config`, `--env` |
| `Cypress.*` | 43 | `env` (4,500), `config` (859), `expose` (430), `log` (331), `on` (230), `$`, `_`, `Buffer`, `Promise`, `Blob`, `sinon`, `dom`, `automation`, `session` |
| Languages | 44 | TypeScript, JSX, modules of both kinds, packages from `node_modules`, `path` and `Buffer` in the browser |
| Reports | 16 | Mocha's reporters by name: `mocha-junit-reporter` (13), `cypress-multi-reporters` (14), `mochawesome` (7) |
| Features | 4 | Cucumber through `file:preprocessor` |

## Plugins

| Package | Projects |
|---|---:|
| `cypress-real-events` | 16 |
| `cypress-file-upload` | 10 |
| `@cypress/grep` | 9 |
| `@testing-library/cypress`, `@cypress/webpack-preprocessor` | 8 |
| `cypress-axe`, `cypress-split`, `@cypress/code-coverage` | 7 |
| `cypress-plugin-tab`, `cypress-vite` | 6 |
| `cypress-wait-until`, `@simonsmith/cypress-image-snapshot`, `cypress-mochawesome-reporter` | 5 |
| `cypress-terminal-report`, `@percy/cypress`, a preprocessor with esbuild | 4 |
| Cucumber, `cypress-xpath`, `cypress-network-idle`, `cypress-downloadfile` | 3 |

## The order

1. The queue, retries, assertions, elements, `visit`, errors, hooks, isolation, languages, settings: three quarters of the calls.
2. Actions with their events.
3. Requests, and everything that Node does.
4. Clock, stubs, sessions, cookies, frames, other origins, pictures.
5. Plugins and reporters.
6. Tests of components, once it is decided how they are bundled.

Whatever is missing stops its test with its name and line. Nothing passes because it was not understood.
