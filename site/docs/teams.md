---
title: Teams
description: See the runs of a whole team on your own server, and what to fix first.
feature: teams
---

## Where it runs

On a server of your own. `everytest server` is one program that keeps everything in one file, and these pages come from it. People sign in with GitHub, GitLab, Google, Microsoft or a service of yours. [Set up a server](/docs/server/)

Your tests run where they do now, on your computer or in CI. Each run is [sent to the server](/docs/server/#runs) with a key.

## What to fix first

The first page has one line for each reason why tests fail, not one for each failed test. Open a line to see the tests and the runs behind it.

{{shot teams-fix "The first page of a team: the reasons why tests fail, the most important one on top"}}

## One run

A run has the same page while it goes on and afterwards. Its time line shows when each test ran. Open a test to see its steps, its screen, and what came closest to what it looked for.

{{shot teams-run "One run on the server, with its time line and the steps of a test that failed"}}

## Members and roles

An owner invites people with a link that works once, for 7 days. Members make projects and keys, and viewers only look. [What each role may do](/docs/server/#teams)

{{shot teams-people "The members of a team, each with a role"}}

## Projects and keys

CI cannot sign in, so it gets a key. A key is for one project and is shown once. It ends after 90 days, or when you say. [More about keys](/docs/server/#projects-and-keys)

{{shot teams-keys "A project with its keys: who made each, when it was last used and when it ends"}}
