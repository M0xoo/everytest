# EveryTest Cloud

What `everytest server` needs to run in an AWS account without a computer that is always on. Nobody has to use it: the same server
runs on [one computer](../site/docs/server.md).

> Not tried in AWS as a whole yet. The picture of the machines comes from a trial there on 28 December 2026.

| | |
|---|---|
| `account.yml` | Once for each account: a bucket for what is built, and the role that GitHub Actions gets for the tags of releases |
| `copy.yml` | A copy of the cloud: the server as a Lambda function with an address, DynamoDB, S3, and a clock that calls it once a minute |
| `server.yml`, `bootstrap` | What the server is told, and how Lambda starts it |
| `picture/` | The disk of the machines that tests run on: Ubuntu, Node, Chromium, EveryTest, and the door that lets a connection in |
| `setup.sh`, `sign-in.sh`, `remove.sh` | Make all of it, say who people sign in with, and remove it, by hand |
| `pack.sh`, `deploy.sh`, `try/` | Used by [deploy.yml](../.github/workflows/deploy.yml) |

There are two copies, `test` and `live`, with nothing in common but the picture of the machines.

## Set it up

You need `aws`, signed in as somebody who may make roles, and `gh`, `node` and `zip`.

1. `AWS_REGION=eu-north-1 cloud/setup.sh owner/repository`. It prints the address of each copy. Each needs an OAuth
   app of GitHub, and `cloud/sign-in.sh` tells the copy about it. It asks for the secret without showing it.
2. `gh secret set CLOUD_ACCOUNT` with the number of the account, and `gh variable set CLOUD_REGION --body eu-north-1`.
3. Push a tag such as `cloud-v1`. The runs against the test copy fail this first time, as they have no project there.
4. `everytest login --server <address of the test copy>`, make a team on its pages or with the API, then
   `everytest cloud allow owner/repository --to <team>` and `gh variable set CLOUD_PROJECT --body <team>/cloud`.
5. Start the failed job again.

Without step 2 the workflow only builds. A new account of AWS may have 8 GB of machines at once, which is two; ask AWS for more
before you invite people.

Run `setup.sh` again when a `.yml` file here has changed. A new secret or client is used from the next update on.

## Update it, and go back

A tag `v…` updates it together with a release, `cloud-v…` in between. The test copy comes first. If real runs fail there, the live
copy stays as it is.

```sh
AWS_REGION=eu-north-1 cloud/deploy.sh back live   # the version before, with the machines it was tried with
AWS_REGION=eu-north-1 cloud/deploy.sh off live    # the switch for everything: nobody gets an answer, no machine starts
AWS_REGION=eu-north-1 cloud/deploy.sh on live
```

Going back takes seconds, as only a name moves. It works because a version may add to what is in DynamoDB, but not change what is
there. Machines that are on when you switch it off end at their longest time, 10 minutes.

## What it keeps

DynamoDB can go back to any second of the last 35 days, and S3 keeps deleted files for 7 days, both only in case something breaks.
Runs go after 30 days.

## Remove it

`cloud/remove.sh` lists what is there, `cloud/remove.sh test` removes the test copy, and `cloud/remove.sh all` everything, with
all that people have there.
