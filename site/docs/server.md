---
title: A server for a team
description: Run a server that knows who is in your team, and sign in to it.
---

> This is not in a release yet. So far people can sign in, form teams, and see the runs that a key sent; the server does not run tests itself yet.

A server is one program and one file. Write `server.yml`:

```yaml server.yml
listen: 127.0.0.1:4300
address: https://tests.acme.com
store: { plugin: store, file: everytest.db }
sign-in:
  github:
    plugin: oauth
    title: GitHub
    service: github
    client-id: Iv1.0123456789
    client-secret-env: GITHUB_SECRET
```

Then start it next to that file:

```sh
everytest server
```

| | |
|---|---|
| `listen` | The address and port on this computer. The server speaks HTTP, so put a proxy with a certificate in front of it |
| `address` | How others reach it. It has to begin with `https://`, unless it is this computer |
| `on` | What `--on` calls this server; `everytest` if you say nothing |
| `keep-runs` | For how many days runs are kept; 30 if you say nothing |
| `store` | The plugin that keeps what the server knows. `store` keeps it in one SQLite file |
| `ci` | The CI services whose jobs need no key, each with a name of your choice and a plugin; can be left out |
| `sign-in` | The ways to sign in, each with a name of your choice and a plugin. `title` is what people read |

## Signing in

```sh
everytest login --server https://tests.acme.com
```

Your browser opens, and the command waits for it. With several ways to sign in, add one of them: `--with github`. After the first time you can leave `--server` out. `everytest logout` ends the sign-in on the server too.

A sign-in lasts 90 days. It is kept in `~/.config/everytest/servers.json`, which only you can read. The server keeps a hash of it, and no password.

## Teams

Everybody who signs in gets an account of their own. One person can make one team, and invite others with a link that works once, for 7 days.

| | Owner | Member | Viewer |
|---|---|---|---|
| See the team, its projects and their runs | yes | yes | yes |
| Make projects, and keys for them | yes | yes | |
| Limit or delete a project, delete a run, end the keys of others | yes | | |
| Invite, change roles, take people out, delete the team | yes | | |

A team always has an owner. Who is taken out is out at once, and the keys they made stop.

## Projects and keys

A project belongs to an account, and is called `acme/shop`. For what cannot sign in, such as a CI system, make a key. It is for one project, is shown once and ends after 90 days, or when you say. The server keeps a hash of it, and tells when it was last used. A key opens nothing but the runs of its project.

## Runs

With a key, `everytest check` runs your tests where it is, and sends the run to the server while it goes on:

```sh
EVERYTEST_SERVER=https://tests.acme.com EVERYTEST_KEY=everytest_key_… everytest check
```

At the end it prints the address of the run. The server gets what is in `.everytest/runs`: the steps, the requests, the output and the pictures, with the same [passwords](/docs/failures/) hidden. It does not get your code or the name of your computer, and where your project is only if a message says it.

If the server cannot be reached or refuses the key, the command says so, and your tests pass or fail as they would without it. `--record false` keeps and sends nothing. Runs with `--on` are not sent yet.

### From CI without a key

GitHub Actions and GitLab can prove which repository a job belongs to, so you have no secret to keep. Name them in `server.yml`:

```yaml
ci:
  github: { plugin: oidc, service: github }
```

An owner allows the repository once, and says which account gets the runs:

```sh
everytest cloud allow acme/shop-web --to acme
```

In GitHub Actions, the job asks for the right to prove itself, and says which project it is:

```yaml
permissions:
  contents: read
  id-token: write
env:
  EVERYTEST_SERVER: https://tests.acme.com
  EVERYTEST_PROJECT: acme/shop
```

In GitLab, name `gitlab` in `server.yml` the same way, and put a token for your server into `EVERYTEST_ID_TOKEN`:

```yaml
test:
  variables:
    EVERYTEST_SERVER: https://tests.acme.com
    EVERYTEST_PROJECT: acme/shop
  id_tokens:
    EVERYTEST_ID_TOKEN: { aud: https://tests.acme.com }
```

Any job of that repository gets in, on every branch. GitHub gives pull requests from forks no such right, so their tests run and nothing is sent. If the repository is deleted and somebody else takes its name, that one is refused. When a repository is not allowed any more, its jobs stop sending at once.

For a service of your own that speaks OpenID Connect, leave `service` out and give its `issuer`, and as `repository` and `id` the fields of its tokens with the name and the unchanging number.

### Limits

A run can take up to 256 MB. Deleting a run, its project or its team removes its events and pictures from the server for good.

## Services to sign in with

The `oauth` plugin knows `github`, `gitlab`, `google` and `microsoft`. Register an application there, with this address to come back to, where `github` is the name from your `server.yml`:

```text
https://tests.acme.com/v1/signed-in/github
```

The secret stays out of the file: `client-secret-env` names the variable that has it.

For another service, leave `service` out and say where it is:

```yaml
sign-in:
  acme:
    plugin: oauth
    client-id: everytest
    client-secret-env: ACME_SECRET
    authorize-url: https://id.acme.com/authorize
    token-url: https://id.acme.com/token
    person-url: https://id.acme.com/userinfo
    scope: openid profile
```

`id` and `name` say which fields of the answer from `person-url` have the person's unchanging number and their name. They are `sub` and `name` if you say nothing.

## Plugins of your own

`store`, `sign-in` and `ci` take any plugin, by its name or its path. The messages are in [`store.rs`](https://github.com/M0xoo/everytest/blob/main/crates/protocol/src/store.rs), [`sign_in.rs`](https://github.com/M0xoo/everytest/blob/main/crates/protocol/src/sign_in.rs) and [`ci.rs`](https://github.com/M0xoo/everytest/blob/main/crates/protocol/src/ci.rs); ours use nothing else.
