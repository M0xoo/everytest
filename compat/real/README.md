# Suites of real projects

The promise: a team changes one command, and its own suite gives the same results, faster. This folder tests it with the
suites of open source projects.

- `projects/<name>.json` says where a project is, at which commit, how it is installed and which of its tests run.
- `run.mjs` runs that suite in turns with the Playwright the project pins and with EveryTest, and compares every test.
  Then it turns around one expectation in a few tests that pass, and looks whether both see them fail.
  With `1,2,4` as its last argument it only compares these numbers of workers. With `time` it only tells the app's time
  from the tool's, by the rules of [compat/time](../time/README.md).
- `machine.sh` does all of that for one project on a bare Linux machine that is thrown away, Node included, and always
  leaves one JSON file: `machine.sh <everytest> <name> <result.json> [minutes]`.
- `requests.cjs` writes down what the project's own Node servers get, in rounds that are not timed. `run.mjs` compares that
  test by test: passing with both tools is not enough, the app has to have been asked for the same.
- `api.mjs` counts the calls of Playwright's API that real suites make; [API.md](API.md) has the result.
- `judge.mjs` compares. A test that Playwright itself judges in two ways counts as flaky by itself, and proves nothing. If EveryTest never passes it, it counts as different.
- `table.mjs` makes one table of all projects.
- `USE-CASES.md` lists what people do in end-to-end tests, and which project proves each.

This is other people's code. It runs in the workflow "Real projects", on machines that are thrown away and hold no
secrets. Do not run it on your own computer. Nothing of these projects is copied here, only addresses and commits.

## Add a project

```json
{
  "repo": "owner/name",
  "commit": "the full commit",
  "folder": "where its Playwright config is",
  "node": "24",
  "install": ["npm ci", "npm run build"],
  "projects": ["chromium"],
  "useCases": ["sign-in"]
}
```

| Field | What it says |
|---|---|
| `config` | The Playwright config, if it is not the usual one |
| `env` | Variables for everything that runs |
| `start` | Servers to start by hand before the tests: `[{ "command": "…", "url": "…" }]` |
| `reset` | Commands before every run, such as emptying a database |
| `wrap` | What both tools run inside of, such as `["xvfb-run", "-a"]` for apps with windows |
| `tests` | Filters, where all tests would take too long |
| `options` | More options for both tools |
| `rounds` | How often each tool runs the suite; 3 if nothing is said |
| `minutes` | The limit for one run; 8 if nothing is said |
| `flips` | How many tests are turned around; 5 if nothing is said |
