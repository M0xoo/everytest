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

The skill is one file, [`skills/everytest/SKILL.md`](https://github.com/M0xoo/everytest/blob/main/skills/everytest/SKILL.md). Copy its folder to where your agent looks for skills. For Claude Code, in the project you test:

```sh
mkdir -p .claude/skills
cp -R /path/to/everytest/skills/everytest .claude/skills/
```

## What an agent gets from a run

- A failure has the step, the closest matches, errors in the page, and the page as text. No screenshot is needed. See [Read a failure](/docs/failures/).
- The line `Run it again:` has the command for that one test. After a fix, it can [carry on](/docs/carry-on/) from the step that failed.
- `.everytest/last-run.json` has the whole run, for programs.

With the [MCP server](/docs/mcp/), an agent can also try steps in a page that stays open.
