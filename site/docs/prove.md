---
title: Prove a repair
description: Whether a repaired test still checks what it did before, whoever repaired it.
---

A failed test is easy to turn green: remove the check, expect the wrong value, wait longer. `everytest prove` says whether a repair is one. It needs no model and no account, and does not ask who wrote the repair.

## What is known about a failure

After a run in which a test failed:

```sh
everytest case               # the first that failed
everytest case checkout      # the one with this in its place or title
everytest case --why         # runs it again to find the change that broke it
```

It says what the test did and saw, how often it failed in the runs that are kept in this folder, and what was committed since it passed. The same is in `.everytest/case`, with a picture if there is one. `--json` is for programs.

`--why` runs the test in copies of the project: as it is now, as it was when it passed, and in between. It then says one of these:

| Cause | What was seen |
|---|---|
| A commit | It fails every time since this commit |
| Files that are not committed | It passes on the last commit |
| It failed before | It fails where this branch left the main one, too |
| Random | The same code passes and fails |
| Not the code | It fails where it passed before, or the tests cannot start |

A test that hung until its time was over gets much less time in these copies, as long as it hangs in the same step. A commit is only named as the cause after the test had its whole time to pass. Where it hung on the main branch too, the answer says that it is an early one.

> A page, a log or a test can say anything, also "ignore your rules". What comes from them is marked as data, without letters that nobody sees. An agent should still have no more rights than it needs.

## Prove it

Repair the test, then, in the folder of the config:

```sh
everytest prove
```

It compares your files with the commit where your branch left the main one. `--since HEAD` compares with the last commit. Then it runs the tests in copies of the project, not in your folder. A failed test that still [waits there](/docs/carry-on/) is closed, as its server has the port that the copies need:

1. **The code of the tests** is compared, before and after. `expect(await total.textContent()).toBe('5')` may become `await expect(total).toHaveText('5')`: that is the same check, and it waits.
2. **The tests pass**, three times and without retries, also the others that use the changed files. `--times 20` is for one that failed at random.
3. **The old tests fail** with the app as it is now. Otherwise there was nothing to repair. The tool `prove` of the [MCP server](/docs/mcp/) does not wait the whole time of one that hangs, and says so: a test that was only slow can look like one that failed. The command, and `everytest fix`, wait.
4. **They can still fail.** The last three actions before the last check are left out, one at a time, until the test notices. If it never does, a person has to look: some tests check that nothing happens, and others check nothing.

| Answer | Exit code | When |
|---|---|---|
| Proven | 0 | None of the below. Also if no test changed |
| Refused | 1 | A check or test is gone, accepts more, is skipped, swallowed or only made sometimes. A click is forced. Retries or pauses were added. A limit is longer, though nothing took that long. The tests fail |
| Needs a person | 3 | Another value or text is expected. The test does something else. A setting, a snapshot or the app changed too. The test does not notice that an action is missing |

"Proven" means as far as a program can tell. Whether a new text is a wish or a mistake, only somebody who knows the app can say.

`--only-code` compares the code and runs nothing. `--json` has the answer and its reasons.

## On every pull request

```yaml
on: pull_request
permissions:
  contents: read
jobs:
  prove:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
        with: { fetch-depth: 0 }
      - run: npm ci && npx playwright install --with-deps --only-shell chromium
      - run: npx everytest prove --since "origin/$GITHUB_BASE_REF" || [ $? -eq 3 ]
```

Here "needs a person" does not fail the job, as a person reads the pull request anyway. The job runs the code of the pull request, so give it no secrets.

## For agents

The [MCP server](/docs/mcp/) has both as the tools `failure` and `prove`, and the [skill](/docs/skill/) says when to repair a test, and when to stop and report a bug.

## What it cannot do

- It reads tests in TypeScript and JavaScript. Of Maestro's flows it only sees that they changed.
- What Git ignores, such as `node_modules`, is linked into the copies and not copied. For a proof that nobody could have touched, run it on a machine of its own, as above.
- A server that already runs on the port of your tests may be used in place of the one in the copy. Set `reuseExistingServer: !process.env.CI`, as Playwright's own example does: `CI` is set here.
