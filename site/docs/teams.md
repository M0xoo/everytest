---
title: Teams
description: See the runs of a whole team on one server, and what to fix first.
feature: teams
---

## Where it runs

- **On your own server:** `everytest server` is part of EveryTest. All pages here come from it, and your runs stay on it. [Set up a server](/docs/server/)
- **Hosted by us:** the same pages, without a server of your own. This is not open yet.

## What to fix first

The first page has one line for each reason why tests fail, not one for each failed test. Open a line to see the tests and the runs behind it.

{{shot teams-fix "The first page of a team: the reasons why tests fail, the most important one on top"}}

## One run

A run has the same page while it goes on and afterwards. Its time line shows when each test ran. Open a test to see its steps, its screen, and what came closest to what it looked for.

{{shot teams-run "One run on the server, with its time line and the steps of a test that failed"}}

## Members and roles

Invite people with a link. It works once, for 7 days.

{{shot teams-people "The members of a team, each with a role"}}

| Role | What it may do |
|---|---|
| Viewer | See the team, its projects and their runs |
| Member | Make projects and keys as well |
| Owner | Invite people, change roles, and limit or delete projects as well |

Who is taken out of the team is out at once, and the keys they made stop.

## Projects and keys

CI cannot sign in, so it gets a key. A key is for one project, is shown once, and ends after 90 days or when you say.

{{shot teams-keys "A project with its keys: who made each, when it was last used and when it ends"}}

[Send a run with a key](/docs/server/#runs)
