---
title: MCP server
description: Lets a coding agent run your tests, and try steps in a page or program that stays open.
---

`everytest mcp` is a server for the [Model Context Protocol](https://modelcontextprotocol.io). It talks over stdin and stdout.

## Add it to your agent

Claude Code:

```sh
claude mcp add everytest -- everytest mcp
```

Codex:

```sh
codex mcp add everytest -- everytest mcp
```

GitHub Copilot CLI:

```sh
copilot mcp add everytest -- everytest mcp
```

Gemini CLI:

```sh
gemini mcp add everytest everytest mcp
```

Others take it in a file, such as `.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "everytest": { "command": "everytest", "args": ["mcp"] }
  }
}
```

If your agent does not find `everytest`, give it the whole path: `~/.everytest/bin/everytest`, written out. It works in the folder it is started in. Every tool that runs something also takes a `directory`.

> Codex gives a tool 60 seconds. Long runs and `prove` can need more: set `tool_timeout_sec = 600` under `[mcp_servers.everytest]` in `~/.codex/config.toml`.

## Tools

| Tool | What it does |
|---|---|
| `run_tests` | Runs tests and answers with the [failures](/docs/failures/). `on` names [another machine](/docs/remote/) to run them on |
| `failure` | Says all that is [known about a failed test](/docs/prove/), and with `why` what broke it |
| `prove` | Says whether a repaired test [still checks what it did before](/docs/prove/) |
| `list_tests` | Lists tests with their files and lines |
| `try_steps` | Does steps in a page, terminal or app that stays open, and shows what is there then |
| `list_plugins` | Lists the [plugins](/docs/write-a-plugin/) that are installed, and what each is for |
| `profile_run` | Says what the time of the last run [went on](/docs/profile/) |
| `read_docs` | Reads a page of these docs, or all that a plugin can do |

## The runs on your team's server

A [server of your team](/docs/server/) speaks the same protocol at `/v1/mcp`, so an agent can read what failed in CI without having the tests or EveryTest. It needs a [key](/docs/server/#projects-and-keys) of the project:

```sh
claude mcp add --transport http team-tests https://tests.acme.com/v1/mcp --header "Authorization: Bearer $EVERYTEST_KEY"
```

| Tool | What it does |
|---|---|
| `list_runs` | Lists the last runs of the project, newest first |
| `look_at_run` | Says all that is needed to mend what failed: the test with its file and line, the step and what was there instead, the screen, errors of the page, requests that failed, whether it fails on `main` too, and the command that runs it again |

Both only read.

## Try steps before writing a test

`try_steps` takes the code of a test, a few lines at a time:

```json
{ "code": "await page.goto('/cart');\nawait page.getByRole('button', { name: 'Pay' }).click();" }
```

The answer has what the code printed, what went wrong, and the page as text. The next call goes on from there, also after a step that failed.

- It uses your config: its `baseURL`, its `webServer`, and the projects it depends on.
- In a [Cypress](/docs/cypress/) project the steps use `cy`, as in the body of an `it`. With `"component": true` they are those of a
  component test and may begin with `import`: `import App from './src/App'; cy.mount(<App />);`, each on a line of its own.
- `fixtures` names what the steps use, such as `["terminal"]` or `["page", "android"]`. It is `page` at first.
- `test_from` names a file that exports a `test` with your own fixtures.
- An action waits up to 5 seconds. Pass a `timeout` to one that needs longer.
- Variables do not last from one call to the next.

## A step that seems stuck

A step that looks for a button with a new name waits its whole time, often 30 seconds. `run_tests` tells your agent of it after about 6. The answer has the step, the closest matches or what lies over the element, and the page as text.

It is a hint, not a verdict. The run goes on, and the step may pass. Your agent can:

- wait for the end, with `{ "go_on": true }`
- mend the test or the app, and run it again. That stops the run, and so do `try_steps`, `failure` and `prove`

There is no hint while the page changes, while a request is open, or while another test in the run gets on. Tests that run in Node have none, and neither do steps in a terminal or an app. Reports never mention it.

## Plugins that others wrote

A program called `everytest-notes` on your `PATH` is there for the agent like the plugins that come with EveryTest: `list_plugins`
names it, `read_docs` with the page `notes` answers its actions with their descriptions, and `try_steps` with `["notes"]` uses it.
So the descriptions in a plugin are all that an agent knows about it.

What is open closes after ten minutes without a call, when `run_tests`, `prove` or `failure` with `why` runs in the same folder, or on `everytest stop`.
