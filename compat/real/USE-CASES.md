# What people do in end-to-end tests

Every row needs at least one real project whose tests of it end the same with EveryTest as with their own tool. That is
the measure of 100%.

"Suites" says in how many of 63 popular public projects with Playwright the code does it, and in how many files. It was
counted on 28 December 2026 in 19,142 files of their tests, by searching for the calls. Rows without a number come from
the feature lists of Playwright and Maestro, or cannot be counted by searching.

"State" is **proved** when all tests of a project that do it end the same, **partly** when some do not, and
**not covered** otherwise, with what is missing.

## Signing in and people

| Use case | Key | Suites | Projects here | State |
|---|---|---|---|---|
| Sign in through the pages of the app | `sign-in` | – | bulletproof-react, epic-stack | not run yet |
| Sign in once, and start every test with the stored state | `stored-state` | 22 (450 files) | bulletproof-react | not run yet |
| Several users at once, each in a context | `several-users` | 34 (334 files) | – | **not covered**: no project chosen yet |
| Passkeys and virtual authenticators, through CDP | `passkeys` | 29 (103 files) | epic-stack | not run yet |
| Mails and codes that the app sends | `local-mail` | – | epic-stack | not run yet |

## Pages

| Use case | Key | Suites | Projects here | State |
|---|---|---|---|---|
| Typing and shortcuts | `keyboard` | 49 (1,869 files) | actual, quill, tiptap | not run yet |
| Composed input, as for Chinese or Japanese | `input-methods` | – | quill | not run yet |
| Copy and paste | `clipboard` | 40 (359 files) | quill, tldraw | not run yet |
| Canvas, drawing with the mouse | `canvas` | 41 (606 files) | mafs, tldraw | not run yet |
| Drag and drop | `drag-and-drop` | 18 (92 files) | tiptap, tldraw | not run yet |
| Uploads and file choosers | `uploads` | 35 (269 files) | actual, epic-stack | not run yet |
| Downloads | `downloads` | 33 (103 files) | tldraw | not run yet |
| Frames | `frames` | 32 (260 files) | – | **not covered**: no project chosen yet |
| Pop-ups and new tabs | `popups` | 29 (125 files) | – | **not covered**: no project chosen yet |
| Dialogs of the browser | `dialogs` | 25 (52 files) | bulletproof-react | not run yet |
| Context menus | `context-menus` | – | bruno | not run yet |
| Back, forward, scroll positions | `history` | – | tanstack-router | not run yet |
| Code in the page | `evaluate` | 43 (235 files) | tiptap | not run yet |
| Functions of the test, called by the page | `exposed-functions` | 15 (64 files) | – | **not covered**: no project chosen yet |
| Handlers for overlays that appear at any time | `overlays` | 6 (17 files) | – | **not covered**: no project chosen yet |
| Pages without JavaScript | `without-javascript` | – | svelte-kit | not run yet |
| PDF of a page | `pdf` | 2 (6 files) | – | **not covered**: no project chosen yet |

## The browser around the page

| Use case | Key | Suites | Projects here | State |
|---|---|---|---|---|
| Phones and touch, emulated | `mobile-emulation` | 24 (142 files) | actual, mafs, tldraw | not run yet |
| Locale and time zone | `locale` | 35 (288 files) | – | **not covered**: no project chosen yet |
| A clock the test controls | `clock` | 21 (63 files) | – | **not covered**: no project chosen yet |
| Permissions and location | `permissions` | 40 (288 files) | – | **not covered**: no project chosen yet |
| Dark mode, reduced motion, print | `color-scheme` | 25 (139 files) | – | **not covered**: no project chosen yet |
| Console and errors of the page | `console` | 46 (419 files) | msw, tanstack-router | not run yet |
| Certificates that nobody signed | `https-errors` | – | quill | not run yet |
| Chrome instead of Chromium | `chrome-channel` | – | astro | not run yet |
| Browser extensions | `extensions` | 4 (38 files) | – | **not covered**: no project chosen yet |
| Coverage of JavaScript | `coverage` | 3 (8 files) | – | **not covered**: no project chosen yet |
| The DevTools protocol | `cdp` | 29 (103 files) | – | **not covered**: no project chosen yet |

## Network

| Use case | Key | Suites | Projects here | State |
|---|---|---|---|---|
| Answers made up by the test | `network-mocking` | 51 (701 files) | msw, svelte-kit | not run yet |
| Recorded traffic (HAR) | `har` | 1 (6 files) | – | **not covered**: no project chosen yet |
| Web sockets | `web-sockets` | 13 (52 files) | msw | not run yet |
| Service workers | `service-workers` | 10 (79 files) | msw | not run yet |
| Requests to an API beside the page | `api-requests` | 48 (659 files) | epic-stack | not run yet |
| Suites that only test an API | `api-only` | – | umami-api | not run yet |

## Expectations

| Use case | Key | Suites | Projects here | State |
|---|---|---|---|---|
| Accessibility rules (axe) | `accessibility` | 10 (57 files) | – | **not covered**: no project chosen yet |
| Snapshots of the accessibility tree | `aria-snapshots` | 8 (73 files) | – | **not covered**: no project chosen yet |
| Screenshots compared with stored ones | `visual-comparison` | 13 (310 files) | mafs, tldraw | not run yet |
| Other stored snapshots | `file-snapshots` | 14 (133 files) | – | **not covered**: no project chosen yet |
| Soft, polling and retried expectations | `polling` | 50 (1,369 files) | – | **not covered**: no project chosen yet |
| Matchers of the project | `custom-matchers` | 8 (10 files) | actual | not run yet |

## How suites are built

| Use case | Key | Suites | Projects here | State |
|---|---|---|---|---|
| Fixtures | `fixtures` | 47 (393 files) | bruno, epic-stack, msw, quill, svelte-kit, tldraw | not run yet |
| Fixtures of a worker | `worker-fixtures` | 19 (84 files) | astro | not run yet |
| Fixtures that always run | `automatic-fixtures` | 14 (49 files) | – | **not covered**: no project chosen yet |
| Fixtures merged from several files | `merged-tests` | 5 (18 files) | – | **not covered**: no project chosen yet |
| Page objects | `page-objects` | 25 (412 files) | actual, bruno, quill | not run yet |
| Tests made in a loop or by an option | `parameterised` | – | svelte-kit | not run yet |
| Named steps | `steps` | 22 (1,006 files) | bruno | not run yet |
| Tests that depend on each other | `serial` | 34 (509 files) | uptime-kuma | not run yet |
| Tests that are known to fail | `expected-failures` | 24 (117 files) | – | **not covered**: no project chosen yet |
| Tags | `tags` | 28 (1,655 files) | – | **not covered**: no project chosen yet |
| Tests in JavaScript | `javascript-tests` | – | svelte-kit, uptime-kuma | not run yet |
| Path aliases | `path-aliases` | – | epic-stack, tiptap | not run yet |
| Monorepos | `monorepo` | – | svelte-kit, tanstack-router, tiptap | not run yet |
| CommonJS | `commonjs` | – | – | **not covered**: no project chosen yet |
| Gherkin (playwright-bdd) | `gherkin` | – | – | **not covered**: no project chosen yet |
| Files that tests read and write | `files` | 53 (1,223 files) | – | **not covered**: no project chosen yet |
| Servers and programs that tests start | `servers-in-tests` | 36 (182 files) | astro, msw | not run yet |

## How suites run

| Use case | Key | Suites | Projects here | State |
|---|---|---|---|---|
| Global set-up and clean-up | `global-setup` | 24 (105 files) | tldraw, umami-api | not run yet |
| Projects that need others first | `project-dependencies` | 20 (72 files) | bulletproof-react, uptime-kuma | not run yet |
| Web servers of the config, with any way to say they are ready | `server-with-a-random-port` | – | tanstack-router | not run yet |
| Shards | `shards` | 8 (11 files) | svelte-kit | not run yet |
| Retries and flaky tests | `retries` | – | – | **not covered**: no project chosen yet |
| Attachments | `attachments` | 24 (120 files) | uptime-kuma | not run yet |
| Reporters of the project | `custom-reporter` | 14 (48 files) | umami-api | not run yet |
| Traces by hand | `tracing` | 4 (25 files) | – | **not covered**: no project chosen yet |
| Files that change while the app runs | `hot-reload` | – | astro | not run yet |

## Around the app

| Use case | Key | Suites | Projects here | State |
|---|---|---|---|---|
| Databases | `database` | 11 (158 files) | epic-stack, umami-api, uptime-kuma | not run yet |
| Containers (testcontainers, compose) | `containers` | 2 (41 files) | umami-api | not run yet |

## Other things than pages

| Use case | Key | Suites | Projects here | State |
|---|---|---|---|---|
| Component tests | `component-tests` | 0 | mafs | not run yet |
| Electron | `electron` | 9 (24 files) | bruno | not run yet |
| Programs in a terminal | `terminal` | – | – | **not covered**: no project chosen yet |
| Maestro flows on Android | `android-flows` | – | – | **not covered**: no project chosen yet |
| Maestro flows on iPhones | `ios-flows` | – | – | **not covered**: no project chosen yet |
| Firefox and Safari | `firefox-webkit` | – | – | **not covered**: no project chosen yet |

0 of 79 use cases are proved.
