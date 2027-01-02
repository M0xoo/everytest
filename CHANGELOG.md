# Changelog

What users notice, newest first, in the form of [Keep a Changelog](https://keepachangelog.com). There is no release yet.

## [Unreleased]

### Added

- Playwright test files run too. Their TypeScript is translated and runs in Rust; files that cannot be translated yet run in
  Node, and the run says why.
- Tests of web pages in Chromium, with frames, network routes, web sockets, workers, downloads, screenshots, videos and traces.
- Tests of command line programs in a terminal, full-screen ones too.
- Tests of Android apps, on emulators that EveryTest starts itself or on a phone you name by its serial number or address.
  A phone that is connected but not named is left alone, and one that is named is left as it was, also when the run is killed.
- Tests of iPhone and iPad apps, in simulators, or on an iPhone you name, which is not tried on a real one yet.
- Tests of Mac apps: several windows, dialogs, menus, tables and web content. With `shown: true` also double
  clicks, drag and drop and file panels.
- Tests of Electron apps with Playwright's `_electron`, unchanged. On a Mac their windows stay invisible.
- Tests of Windows apps, on a desktop of their own that nobody sees.
- Tests of Linux apps made with GTK, Qt or a web view, on X11 and on Wayland, on a display of their own that nobody sees.
- Tests of SQLite, Postgres, MySQL and MariaDB databases. Every test gets a database of its own, on a server that EveryTest starts or one you name.
- Tests of what an app keeps in Redis or Valkey, with an empty database for every test.
- Tests of what an app keeps in MongoDB, with a database for every test.
- Tests of what an app sends through RabbitMQ, with a virtual host for every test.
- Tests of what an app sends through Kafka, with a broker without topics for every test.
- Tests of the mails an app sends, with a mail server for every test that delivers nothing.
- Tests of the files an app keeps in S3 or a server that speaks like it, with a bucket for every test.
- Flows of Maestro, on Android, on the web and in iPhone simulators. Compared with Maestro 2.14.0 from outside both tools, these
  commands leave the same behind:
  - on Android 16: `addMedia`, `back`, `clearState`, `copyTextFrom`, `eraseText`, `hideKeyboard`, `inputText`, the `inputRandom`
    commands, `killApp`, `launchApp` with `arguments` and `permissions`, `longPressOn`, `openLink`, `pasteText`, `pressKey`,
    `scrollUntilVisible`, `setAirplaneMode`, `setClipboard`, `setDarkMode`, `setLocation`, `setOrientation`, `setPermissions`,
    `startRecording`, `stopApp`, `takeScreenshot`, `tapOn`, `toggleAirplaneMode`, `toggleDarkMode` and `travel`; `scroll` and
    `swipe` as well, except right after the app starts, when Maestro's finger moves nothing
  - on the web: `clearState`, `copyTextFrom`, `eraseText`, `inputText`, the `inputRandom` commands, `launchApp`, `longPressOn`,
    `pasteText`, `pressKey`, `setClipboard`, `startRecording`, `takeScreenshot` with `cropOn` and `tapOn`
  - on an iPhone: `addMedia`, `clearKeychain`, `clearState`, `copyTextFrom`, `doubleTapOn`, `eraseText`, `hideKeyboard`, `inputText`,
    the `inputRandom` commands, `killApp`, `launchApp` with `arguments` and `permissions`, `longPressOn`, `openLink`, `pasteText`,
    `pressKey`, `scroll`, `scrollUntilVisible`, `setClipboard`, `setDarkMode`, `setLocation`, `setOrientation`, `setPermissions`
    (notifications too), `startRecording`, `stopApp`, `swipe`, `takeScreenshot` with `cropOn`, `tapOn`, `toggleDarkMode` and `travel`

  The others are not proven yet.
- `assertWithAI`, `assertNoDefectsWithAI` and `extractTextWithAI` in flows of Maestro ask your own agent, such as
  `--agent command --option run='claude -p --allowedTools Read'`. Without one they are passed over, and the run says so.
- Cypress's end-to-end tests run as they are, in Chromium, for projects with Cypress 13 to 16. Each project gets the behaviour of its
  own version. `cy.prompt` does not run yet; it and commands EveryTest does not know stop with their name.
- Cypress's component tests of React and Vue run with `everytest check --component`, with the Vite or webpack of your project, a
  `devServer` function of its own, Next.js 14 to 16 or Create React App. With Vite or webpack a test that failed is carried on, and
  an agent tries steps with a component that stays.
- The reporter of a Cypress project, its own or one from npm, hears of each test what it hears in Cypress.
- Plugins that listen to Cypress's command log get page loads, requests, sessions and the details of each command, as in Cypress.
- Cypress plugins with commands that ask again themselves run, as `cypress-xpath` and `cypress-pipe` do. A command or a `then` of a
  Cypress project may return a promise next to `cy` commands.
- In a Cypress project a test goes on from the command that failed, an agent tries `cy` commands in an open page, secrets are hidden,
  and `everytest check` takes the options of `cypress run`.
- Tests written for Appium run on Android emulators, unchanged and in their own language: start `everytest appium` instead of
  `appium`. Commands and capabilities it does not know stop with their name. iPhones are not there yet. For typing like a keyboard on the
  screen and for notifications it installs a small app on the phone, `org.everytest.companion`.
- `everytest server setup` writes `server.yml`, checks the computer, and gives its owner a link to sign in with. No other service is needed
  to begin.
- The server also runs in containers, with a compose file whose proxy gets the certificate by itself, or as a service of Linux:
  `everytest server setup --service`.
- Coding agents can read the runs on a server over MCP, at `/v1/mcp`, and get all they need to mend a failure in one answer. That and
  `everytest show` now also say which requests failed, and whether a test fails on `main` too.
- Programs of your own can read the runs on a server with a key, page by page. Each answer says how often the key can still read in this
  minute. `/v1/openapi.json` describes all of it, so tools can make a client.
- `everytest server backup` and `restore` keep and move everything that a server has, an update makes a copy first, and
  `everytest server check` says what is wrong with a server, and what to do about it.
- A key of a project can be made to only read: it sees the runs, and can neither send nor stop one.
- In GitHub Actions, `--reporter=github` shows the results and what failed on the page of the job, for pull requests from forks too.
- Webhooks: a server tells other programs when a run fails, passes again or is stopped. Messages are signed, and sent again until
  somebody takes them.
- A channel of Slack, Microsoft Teams or Discord can hear when the tests of `main` fail, and when they pass again. Plugins can do so for other chats.
- A plugin can tell a pull request how its runs go, once its CI job has proved its repository. A plugin for GitHub comes later.
- A merge request on GitLab shows how its runs go, in one comment that each run renews.
- An issue in Jira or Linear, or an incident in PagerDuty, can be open for as long as `main` fails. Or somebody gets a mail. Plugins can do so elsewhere.
  These connections, the chats and GitLab were tested with stand-ins only so far.
- `everytest cloud runs`, `run`, `wait` and `stop` list, show, wait for and stop the runs on a server, with `--json` for scripts.
- `everytest cloud again` runs the tests of such a run again in your project, all or with `--failed` those that failed.
- `everytest check --on everytest` runs tests on a team's own computers: each run gets a container on the computer of the server, or
  one of several computers over SSH, and leaves nothing there.
- A server whose disk is almost full takes no new runs and says why, and deleting runs gives their room back to the disk.
- `everytest check --on office` runs the tests on another machine, over SSH, a command or a plugin of your own, and goes on when
  the connection breaks. `everytest attach` picks a run up again, also one of another computer, by the
  address that `everytest machine office` shows. A machine with another system gets its programs from the release.
- `everytest.yml` says what a run needs: setup, the app, variables and the names of secrets. Runs at the same time get folders and
  ports of their own. `everytest sandbox` checks the file and shows what would run.
- `everytest server` runs a server for a team, and `everytest login` signs in to it with GitHub, GitLab, Google, Microsoft or a
  service of your own. With a key, `everytest check` sends its run there while it goes on;
  jobs of GitHub Actions and GitLab need none.
- Plugins, in any language, for everything else. One written for an older or a newer EveryTest works too, as far as both know the same.
- `plugins` in the config: which program stands for a name, also in place of a plugin that comes with EveryTest.
- `everytest plugin new` and `everytest plugin check` for each kind of plugin: an example to start from, and what it has to do.
- Test files in formats of your own: a plugin writes them as tests, with failures at the lines of the original, or runs them
  itself.
- Secret options of plugins: `{ secret: 'NAME' }` takes the value from the environment, or from a plugin for your password store.
- Reports of your own: a plugin that is told what happens in a run while it goes on.
- `screenshot` and `video` for terminals, desktop apps and apps on Android and iOS, with the same modes as for pages.
- The end of a run says why tests were skipped, each reason once with the number of its tests.
- `everytest profile` also says what would make a run faster, with the line, the evidence and about how much it saves.
- `everytest profile` says what the time of a run went on, compares two runs, and writes a trace for Perfetto. Plugins can say it
  about their actions.
- The report `html`: a page with the pictures, videos and traces of every test. Click a step to see that moment in the video.
- Failures with the closest matches, the steps so far and the page as text.
- A failed test waits where it stopped, and the next run carries on from there. A server that only shows a change after a restart
  is restarted for it.
- `everytest.aside.json` sets a flaky test aside, with a reason and an end date: it still runs and is reported, but does not fail the
  run.
- A background session that stays ready for the next run, and `isolate: false` for tests that share a browser context.
- Passwords stay out of steps, reports, traces and what `--watch` and the MCP server tell: what a test types into a password field
  or expects there, what an address says after names such as `?token=`, and environment variables with names such as
  `SHOP_PASSWORD` or `API_TOKEN`.
- The command line options of `playwright test`, and the reports `list`, `line`, `dot`, `github`, `json`, `junit` and
  `blob`. Reporters of your own run through your project's Playwright.
- `--ui` opens the project in Studio.
- `--debug` and `PWDEBUG=1` stop before each step until you go on, and `page.pause()` stops there.
- `EVERYTEST_NODE` names the Node to use where one is needed.
- Test files that `.gitignore` names are left out if no `testDir` is given, and `respectGitIgnore` changes that, as in Playwright.
- `everytest fix` has an agent of your choice repair a failed test in a copy of the project, and proves the repair. A plugin starts the
  agent: `command` runs any command, and `acp` talks with agents that speak the Agent Client Protocol.
- `everytest fix --propose github` opens a draft pull request with a repair that is proven. Plugins can show it in other places.
- `everytest prove` says whether a repaired test still checks what it did before, whoever repaired it: it compares the code, and
  runs the tests before and after. `everytest case` says all that is known about a failure, and with `--why` which commit it is from.
- Coding agents have both as the tools `failure` and `prove` of `everytest mcp`, and the skill says when to repair a test and when to
  report a bug instead.
- An MCP server and a skill for coding agents. An agent sees every installed plugin, also yours, with all that it can do.
- Studio, a desktop app that shows a run step by step and helps to fix a failed test, and `--watch`, which tells other programs
  what happens in a run. After `everytest login` it shows the runs of a team too, and what went wrong in them.
- A session that has nothing to do lets go of an Android phone after two seconds, so that other tools can use it. If a phone is in
  use, the error says by which run.
- An installer for macOS, Linux and Windows, and a package for npm with types for editors.
