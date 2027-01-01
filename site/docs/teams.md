---
title: Teams
description: See the runs of a whole team on your own server, and why tests fail.
feature: teams
---

## Where it runs

On a server of your own. `everytest server` is one program that keeps everything in one file, and these pages come from it. People sign in with GitHub, GitLab, Google, Microsoft or a service of yours. [Set up a server](/docs/server/)

Your tests run where they do now, on your computer or in CI. Each run is [sent to the server](/docs/server/#runs) with a key.

## The runs

The first page lists the runs of all projects, the newest first: the commit, its branch, how many tests failed, and who started it. Show only the failed ones, or find one by its words.

{{shot teams-fix "The runs of a team, the newest first"}}

## One run

A run opens on the first test that failed. Choose a step to see the screen after it. The failed step says why, and what came closest to what it looked for. While the run goes on, the page follows it.

{{shot teams-run "One run on the server: a test that failed, its screen and its steps"}}

## Members and roles

An owner invites people with a link that works once, for 7 days. Members make projects and keys, and viewers only look. [What each role may do](/docs/server/#teams)

{{shot teams-people "The members of a team, each with a role"}}

## Projects and keys

CI cannot sign in, so it gets a key. A key is for one project and is shown once. It ends after 90 days, or when you say. [More about keys](/docs/server/#projects-and-keys)

{{shot teams-keys "A project with its keys: who made each, when it was last used and when it ends"}}

## Use the runs elsewhere

- **In a chat or a tool of yours:** the server can tell it when a run fails or passes again. [Webhooks](/docs/webhooks/)
- **In a terminal or a script:** `everytest cloud` lists runs, waits for one and stops it. [From the command line](/docs/server/#from-the-command-line)
