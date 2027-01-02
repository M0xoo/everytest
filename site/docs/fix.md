---
title: Repair tests with an agent
description: everytest fix has an agent of your choice repair a failed test in a copy of your project, and proves the repair where the agent has no say in it.
---

After a run in which a test failed:

```sh
everytest fix --agent command --option run='claude -p --permission-mode acceptEdits'
```

The agent is yours, with the sign-in it already has on this computer. EveryTest never sees its key. `command` runs any command that reads its task from stdin. [Another plugin](/docs/write-an-agent/) can start an agent in its own way.

`everytest fix orders.spec.ts:12` repairs that test, and without a name it is the first that failed.

## What happens

1. EveryTest runs the test again, also as it was before, to [see why it fails](/docs/prove/#what-is-known-about-a-failure). If it passes now, or the cause is not the code, no agent is asked.
2. The agent works in a copy of your project. It gets all that is known about the failure as its task.
3. Only its changes to files of tests are taken. Changes to the app or to settings are refused.
4. `everytest prove` says [whether the repair is one](/docs/prove/), in another copy. If it is refused, the agent hears why and tries once more.
5. The repair is in `.everytest/fix/repair.patch`. Your folder stays as it was, until you take it:

```sh
git apply .everytest/fix/repair.patch
```

## What comes of it

| Answer | Exit code | When |
|---|---|---|
| Proven | 0 | The repair is right as far as a program can tell |
| Refused | 1 | The test would prove less, still fails, or the agent changed something else or did not end in time |
| Needs a person | 3 | Another value is expected now, or the agent changed nothing, for example because the app is wrong |

`--json` is for programs. The last words of the agent are shown as well. Nobody checked those.

## Limits

`--minutes 20` is for all tries together, and `--tries 2` says how many there are. At the end of its time, the agent is ended with all it started. Limits for money are up to your agent, such as `--max-budget-usd` of Claude Code.

## A draft pull request

```sh
everytest fix --agent command --option run='claude -p --permission-mode acceptEdits' --propose github
```

If the repair is proven, this opens a draft pull request on GitHub with it. Nobody gets one for a repair that is refused or that needs a person. EveryTest never merges.

- **Your folder and your branches stay as they are.** The branch, `everytest/fix-…`, is written over GitHub's API. The commit that was repaired has to be on GitHub, and nothing may be left to commit.
- **One for each cause.** The next repair of the same test renews it. While one waits, other tests that broke with the same commit get none.
- **Yours once you touch it.** If somebody commits to its branch, EveryTest leaves it alone. If somebody closes it, this repair is not offered again.
- **It shows the proof**, and the last words of the agent as text in which no link, name or command works.

The token is the one in `GITHUB_TOKEN` or `GH_TOKEN`, or that of `gh auth login`. It may write contents and pull requests, and no more. The plugin keeps both variables from the agent and from the tests that prove the repair. An agent on your own computer can still use `gh` as you can.

`--propose-option repository=owner/name` names another repository than that of `origin`, and `api=https://github.example.com/api/v3` your own GitHub.

In GitHub Actions:

```yaml
permissions:
  contents: write
  pull-requests: write
steps:
  - uses: actions/checkout@v7
    with:
      fetch-depth: 0
      persist-credentials: false
      ref: ${{ github.head_ref || github.ref_name }}
  # … install, and run the tests
  - if: failure()
    run: npx everytest fix --agent command --option run='your-agent' --propose github
    env:
      GITHUB_TOKEN: ${{ github.token }}
```

- Without `persist-credentials: false`, the checkout leaves the token in a file that the agent can read.
- GitHub starts no checks for a pull request that was opened with the token of a workflow. Somebody has to start them, or you use the token of a GitHub App.
- The settings of the repository have to allow that GitHub Actions creates pull requests.
- A pull request from a fork gets no token that can write, so there is no repair for it.

Something else than GitHub takes [a plugin](/docs/write-a-publisher/).

## What it cannot do

- **The agent is not locked in.** It has the rights that its command has on this computer, and its own rules for what it may do. The copy keeps your files apart, and is no sandbox. What Git ignores, such as `node_modules`, is linked into it.
- The project has to be a Git repository.
- What a page or a log says reaches the agent, marked as data. An agent can still fall for it. That is why it has no say in the proof.

## Agents that speak the Agent Client Protocol

[Many agents](https://agentclientprotocol.com/get-started/agents) can be driven by other programs over this protocol. Name the command that starts yours that way:

```sh
everytest fix --agent acp --option run='opencode acp'
```

You see each thing it does, and it gets our [MCP server](/docs/mcp/) without more options. On a second try it still knows the first. Sign in with your agent before, as EveryTest does not do it for you.

Such an agent asks before it does some things. Nobody is there to answer, so these rules do:

- It may do each thing once, and is never given a permission that lasts.
- It may not change files outside of its copy of the project, nor change its own mode.

An agent asks only what its own settings say. So these rules are no sandbox either.

## With the tools of EveryTest

`{tools}` in the command becomes a file that names our [MCP server](/docs/mcp/), so that the agent can run tests and try steps:

```sh
everytest fix --agent command --option run='claude -p --permission-mode acceptEdits --mcp-config {tools} --allowedTools mcp__everytest'
```
