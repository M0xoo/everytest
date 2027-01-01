---
title: Skill for agents
description: One file that tells a coding agent how to set up EveryTest, run tests, fix failures and write new ones.
short: Skill
---

## Give it to your agent

Paste this into your coding agent, in the project you want to test:

```prompt
Set up EveryTest from https://github.com/M0xoo/everytest and read its skill. Then run this project's tests with it, or write a first one if there are none.
```

## Keep it

The skill is one file, [`skills/everytest/SKILL.md`](https://github.com/M0xoo/everytest/blob/main/skills/everytest/SKILL.md). Copy its folder to where your agent looks for skills, in the project you test:

| Agent | Folder |
|---|---|
| Claude Code | `.claude/skills` |
| Codex, GitHub Copilot, Cursor, Gemini CLI | `.agents/skills` |

```sh
mkdir -p .agents/skills
cp -R /path/to/everytest/skills/everytest .agents/skills/
```

## Let it repair tests

Add this to the file with your rules for agents. That is `CLAUDE.md` for Claude Code, `GEMINI.md` for Gemini CLI, and `AGENTS.md` for Codex, GitHub Copilot and Cursor:

```markdown
## Failed tests

- Before you change a test that fails, run `everytest case --why`. It says what broke it.
- If the app is wrong, leave the test as it is and report the bug.
- If another value or text would have to be expected, ask me first.
- After you changed a test, run `everytest prove`. Hand over only what is proven. If it needs a person, show me the reasons.
- Never skip a test, set it aside, or add retries, pauses or forced clicks to make it pass.
```

Then ask for it:

```prompt
The test "checkout" fails. Find out why, and repair it if the test is wrong. Prove the repair. If the app is wrong, change nothing and tell me.
```

An agent can still ignore its rules. The [check on every pull request](/docs/prove/#on-every-pull-request) does not depend on them.

## What an agent gets from a run

- A failure has the step, the closest matches, errors in the page, and the page as text. No screenshot is needed. See [Read a failure](/docs/failures/).
- The line `Run it again:` has the command for that one test. After a fix, it can [carry on](/docs/carry-on/) from the step that failed.
- `.everytest/last-run.json` has the whole run, for programs.

- `everytest case --why` says what broke a test, and `everytest prove` whether its [repair is one](/docs/prove/).

With the [MCP server](/docs/mcp/), an agent can do all of this with tools, and try steps in a page that stays open.
