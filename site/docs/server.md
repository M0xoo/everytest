---
title: A server for a team
description: Run a server that knows who is in your team, and sign in to it.
---

> This is new and can still change.

A server is one program and one file. In an empty folder, on the computer where it will run:

```sh
everytest server setup
everytest server
```

`setup` asks for two things: the address that others will use, and your name. To try the server on this computer only, press Enter twice. It checks that the port is free, that the disk has room and that the address is known, and tells you what to do if not. Then it writes `server.yml` and prints a link.

The link signs you in as the owner. It works once, within 15 minutes. Give it to the command on your own computer:

```sh
everytest login --link https://tests.acme.com/v1/owner/…
```

If the link is over, or you need to sign in on another computer, run `everytest server link` next to `server.yml`. Each new link ends the one before, but nobody is signed out by it. Whoever can run commands there can sign in as the owner, so choose who may use that computer.

For scripts, all answers are options: `everytest server setup --address https://tests.acme.com --listen 127.0.0.1:4300 --name Ada`.

## On a Linux server

Two ways, with the same program. Both start again with the computer.

### With Docker

It needs a name that leads to this computer, and ports 80 and 443. The proxy in it gets the certificate by itself:

```sh
curl -fsSLO https://everytest.dev/compose.yml
echo ADDRESS=tests.acme.com > .env
docker compose up --detach
docker compose exec server everytest server link --name Ada
```

The last command prints the link of the owner. Open it in your browser and press `Sign in`. Then the page asks for the name of your project, makes its [key](#projects-and-keys), and shows the command that sends your first run.

The link works once. To sign in the command on your own computer too, [install EveryTest](/docs/) there, make a second link with `docker compose exec server everytest server link`, and give it to `everytest login --link`.

To change `server.yml`, and then to use it:

```sh
docker compose run --rm server vi server.yml
docker compose restart server
```

What `server.yml` names as a `secret` goes into `.env`, as `GITHUB_SECRET=…`. After a change there, run `docker compose up --detach` again. `ADDRESS` is only for the first start: later, change `address` in `server.yml`, and `ADDRESS` too, as the proxy uses it.

### Without Docker

On Linux with systemd:

```sh
curl -fsSL https://everytest.dev/install.sh | sudo EVERYTEST_INSTALL=/usr/local sh
sudo everytest server setup --service
```

The server runs as a user of its own, `everytest`, and has its files in `/var/lib/everytest`. It speaks HTTP on port 4300 of this computer only, so put a proxy with a certificate in front. With [Caddy](https://caddyserver.com) that is one command:

```sh
sudo caddy reverse-proxy --from tests.acme.com --to 127.0.0.1:4300
```

What `server.yml` names as a `secret` goes into `/etc/everytest.env`, as `GITHUB_SECRET=…`. Only root can read that file. After a change, run `sudo systemctl restart everytest`. Its file is `/var/lib/everytest/server.yml`. With `sudo` in front, `everytest server link`, `check`, `backup` and `restore` find it by themselves: `sudo everytest server link --name Ada` makes a new link.

### How big the machine has to be

A small one is enough. We measured a server with 10,000 kept runs of 40 tests each, while 50 people looked at its pages and 10 runs sent their results at the same time:

| Processors | Memory | 95 of 100 answers came within, for the slowest kind of request |
| --- | --- | --- |
| 1 | 512 MB | 40 ms |
| 0.5 | 256 MB | 45 ms |
| 0.25 | 128 MB | 206 ms |

No request was refused or lost. Take one processor and 512 MB of memory, or more if the system and a proxy share them.

Those runs took 1 GB on the disk, about 100 KB each. Every fifth had one failed test with one picture. Runs with more pictures take more.

This is for the server alone. Tests that run on [machines](#machines-and-limits) need processors and memory of their own.

### With your own certificate, or without the internet

The server itself asks nothing of the internet. Only the proxy does, for its certificate. To give it one of your own, write a `Caddyfile`:

```text Caddyfile
tests.acme.com {
  tls /certs/tests.crt /certs/tests.key
  reverse_proxy 127.0.0.1:4300
}
```

`sudo caddy run` in its folder starts it. With Docker the last address is `server:4300`, and this file goes beside `compose.yml`:

```yaml compose.override.yml
services:
  server:
    volumes: ["/etc/ssl/certs/ca-certificates.crt:/etc/ssl/certs/ca-certificates.crt:ro"]
  proxy:
    command: caddy run --config /etc/caddy/Caddyfile
    volumes: ["./Caddyfile:/etc/caddy/Caddyfile:ro", "./certs:/certs:ro"]
```

If the certificate comes from an authority of your own, whoever goes to the server has to know that authority: the computer of the server, those with the command, and the browsers, which often have a list of their own. On Debian and Ubuntu, and then start the server again:

```sh
sudo cp acme.crt /usr/local/share/ca-certificates/
sudo update-ca-certificates
```

Chrome on Linux has a list for each user: `certutil -d sql:$HOME/.pki/nssdb -A -t C,, -n acme -i acme.crt` adds to it, from the package `libnss3-tools`.

Nothing renews a certificate of your own. Put the new files in the place of the old ones, and then `docker compose restart proxy`, or `sudo systemctl reload nginx`. Until then the proxy shows the old one. `everytest server check` warns in the last 14 days.

Behind nginx, also set `client_max_body_size 0;`. It refuses everything over 1 MB otherwise, and pictures can be larger.

To install without the internet, take `install.sh` and the files of a [release](https://github.com/M0xoo/everytest/releases) there yourself. `EVERYTEST_DOWNLOADS=/srv/everytest` names the folder in which they are in `download/preview/`, or in `download/v0.1.0/` for a version. `docker save` and `docker load` carry the two images of `compose.yml`.

The tests of a team are another matter: Chrome, for one, asks for addresses of Google when it starts.

## When something is wrong

```sh
everytest server check
```

It has a line for each thing that a server needs: that it runs, its address, the certificate, the storage, each way to sign in, each CI service, and the machines. A line that begins with ✗ says what is wrong. With Docker, put `docker compose exec server` in front, which needs a server that runs; for a service, `sudo`.

A server that does not start says why in its log, which is in `docker compose logs server` or `sudo journalctl -u everytest`. It is tried again every few seconds, so it goes on by itself once the port is free or the disk has room. After a change in `server.yml` or to a secret, start it again.

| What you read | What to do |
|---|---|
| another program uses 127.0.0.1:4300 | End that program: `sudo ss -ltnp` shows which it is. Or name another port as `listen`, also in the proxy |
| address already in use, for port 80 or 443 with Docker | The proxy needs both. End the program that has them, and run `docker compose up --detach` again |
| the disk is full, or only a few MB are free | Make room on the disk that has the folder of the server. To keep less from then on, set `keep-runs` to fewer days. Under 1 GB `check` fails; under 320 MB [no new run begins](#limits) |
| cannot reach the address, or it leads to something else or to another server | Correct `address` if the name is wrong. If it is right, look at your DNS, and whether the proxy runs |
| the certificate ended, or is not good | If the proxy gets it by itself, look at the log of the proxy. Ports 80 and 443 have to reach it from the internet, or you give it [a certificate of your own](#with-your-own-certificate-or-without-the-internet), whose authority has to be known here |
| sign-in with … : the client or its secret is wrong | Compare `client-id` and the secret with what the service shows, and start the server again |
| the owner is signed out everywhere | Make a new link: `everytest server link`. The other ways to sign in lead to an account of their own, and not to that of the owner |
| sign-in with … or ci with … : cannot reach the service | See whether the service runs, and whether the computer of the server gets there. If its certificate is from an authority of your own, [the server has to know it](#with-your-own-certificate-or-without-the-internet) |

## Backups

```sh
everytest server backup --to monday
```

This makes the folder `monday` with everything that the server keeps, and `server.yml`. The server goes on meanwhile. The folder has all of your runs in it, so keep it as safe as the server. It does not have the secrets that `server.yml` only names.

To bring it back, stop the server first:

```sh
everytest server restore --from monday --replace
```

Without `--replace` it only fills a server that is empty. In an empty folder on another computer, `restore --from monday` also brings `server.yml`.

For a service, put `sudo` in front of both, and `sudo systemctl stop everytest` before the second. With Docker, the backup is made in the container and then taken out:

```sh
docker compose exec server everytest server backup --to monday
docker compose cp server:/data/monday .
docker compose exec server rm -r monday
```

To bring it back, give the folder to the user of the container, whose number is 1000:

```sh
sudo chown -R 1000:1000 monday
docker compose stop server
docker compose run --rm -v ./monday:/monday:ro server everytest server restore --from /monday --replace
docker compose up --detach
```

What you delete on the server stays in the backups from before, and in `before-update`, until you delete those too.

If your storage plugin makes no backups, the command says so. Then the service behind it has to.

## Updates

Install the new version and start the server again:

```sh
curl -fsSL https://everytest.dev/install.sh | sudo EVERYTEST_INSTALL=/usr/local sh
sudo systemctl restart everytest
```

With Docker:

```sh
docker compose pull
docker compose up --detach
```

If the version is another one than before, the server first copies everything to `before-update`, beside `server.yml`. This needs as much room as the server uses, and replaces the copy of the update before. Each preview is a version of its own, which `everytest --version` shows.

An older version does not open what a newer one wrote if that looks different, and says so. To go back, first bring the copy back with the version that you have, and then install the older one. Runs that came after the update are gone then.

```sh
sudo systemctl stop everytest
sudo everytest server restore --from before-update --replace
# install the older version here
sudo systemctl start everytest
```

With Docker, going back needs the name of the image that you have now, so note it before you update:

```sh
docker image inspect --format '{{index .RepoDigests 0}}' ghcr.io/m0xoo/everytest:preview
```

To go back, stop the server and bring the copy back:

```sh
docker compose stop server
docker compose run --rm server everytest server restore --from before-update --replace
```

Then put the name into `.env` as `EVERYTEST_IMAGE=…`, and run `docker compose up --detach`.

## Moving to another computer

Make a [backup](#backups), stop the old server and take the folder to the other computer. Runs that are sent meanwhile are cut off.

With Docker, put `compose.yml` and `.env` there too, and bring the backup back before the first start. It has `server.yml` in it:

```sh
sudo chown -R 1000:1000 monday
docker compose run --rm -v ./monday:/monday:ro server everytest server restore --from /monday
docker compose up --detach
```

Without Docker, [set the service up](#without-docker) there, and take `server.yml` and `/etc/everytest.env` over from the old one:

```sh
sudo systemctl stop everytest
sudo everytest server restore --from monday --replace
sudo cp monday/server.yml /var/lib/everytest/server.yml
sudo systemctl start everytest
```

Keys, projects, teams and runs are as before. If the address stays the same and its name leads to the new computer, nobody else has to do anything.

With another address, also change:

- `address` in `server.yml`, and `ADDRESS` in `.env` with Docker
- the address to come back to, at each [service to sign in with](#services-to-sign-in-with)
- `EVERYTEST_SERVER`, wherever runs are sent from
- everybody signs in again, in the browser and with `everytest login --server`

Links to runs have the old address in them. To keep them, let the old name lead to the new server too, and give the proxy both, in a [`Caddyfile`](#with-your-own-certificate-or-without-the-internet) that begins with `tests.acme.com, old.acme.com {`. Without the line `tls`, it gets the certificates by itself.

## Leaving

Everything that the server has is in a backup, and you can read it without EveryTest: with the plugin `storage`, `entries` in that folder is a SQLite file. Its table `entries` has the runs and what happened in them, as JSON. Its table `files` has the pictures, and JSON that is too long for the other one. Traces are not there, as the server never gets them. This takes the pictures out:

```sh
mkdir pictures
sqlite3 monday/entries "SELECT writefile('pictures/' || replace(name, '/', '-'), bytes) FROM files WHERE name LIKE '%.jpg' OR name LIKE '%.png'"
```

To remove a server with Docker and everything that it has:

```sh
docker compose down --volumes --rmi all
```

Then delete the folder with `compose.yml` and `.env`. To remove a service:

```sh
sudo systemctl disable --now everytest
sudo rm -r /etc/systemd/system/everytest.service /etc/everytest.env /var/lib/everytest
sudo userdel everytest
sudo rm /usr/local/bin/everytest*
```

## How your team signs in

The link is only for the owner. Before others can sign in, add a way to `server.yml` and start the server again:

```yaml server.yml
listen: 127.0.0.1:4300
address: https://tests.acme.com
storage: { plugin: storage, file: everytest.db }
sign-in:
  github:
    plugin: oauth
    title: GitHub
    service: github
    client-id: Iv1.0123456789
    client-secret: { secret: GITHUB_SECRET }
```

| | |
|---|---|
| `listen` | The address and port on this computer. The server speaks HTTP, so put a proxy with a certificate in front of it |
| `address` | How others reach it. It has to begin with `https://`, unless it is this computer |
| `on` | What `--on` calls this server; `everytest` if you say nothing |
| `keep-runs` | For how many days runs are kept; 30 if you say nothing |
| `storage` | The plugin that keeps what the server knows. `storage` keeps it in one SQLite file, `aws` [in DynamoDB](#dynamodb-and-s3) |
| `files` | The plugin that keeps pictures and other large things; the one of `storage` if you say nothing |
| `ci` | The CI services whose jobs need no key, each with a name of your choice and a plugin; can be left out |
| `connections` | What [tells pull requests](#tell-the-pull-request) how their runs go; can be left out |
| `chats` | The chats that [webhooks](/docs/webhooks/#tell-a-channel) can write to, each with a plugin; can be left out |
| `alerts` | Where something [stays open as long as a branch fails](#an-issue-or-an-incident-while-main-fails); can be left out |
| `machines` | The plugin that has machines for runs, see [below](#machines-and-limits); can be left out |
| `limits` | How much may run on them |
| `private-webhooks` | `true` lets [webhooks](/docs/webhooks/) lead into the network of this server |
| `sign-in` | The ways to sign in, each with a name of your choice and a plugin. `title` is what people read. If you name none, only the owner can sign in |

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
| Limit or delete a project, end the keys of others | yes | | |
| Invite, change roles, take people out, delete the team | yes | | |

A team always has an owner. Who is taken out is out at once, and the keys they made for the team stop. Do that when somebody leaves the company: the service they sign in with no longer lets them in, but a sign-in from before lasts up to 90 days, for their own account.

## Projects and keys

A project belongs to an account, and is called `acme/shop`. Open the address of the server in your browser to make one: the first page after you sign in asks for its name. Runs are sent with a key, also by those who are signed in. The page `Projects and keys` makes one. It is for one project, is shown once and ends after 90 days, or when you say. The server keeps a hash of it, and tells when it was last used. A key opens nothing but the runs of its project.

A program of yours can read those runs with it:

```sh
curl "https://tests.acme.com/v1/accounts/acme/runs?limit=50" -H "Authorization: Bearer $EVERYTEST_KEY"
```

They come newest first, up to 100 at once. If there are more, `next` is in the answer: ask again with `before=` and that number. Each answer to a key says in `RateLimit-Remaining` how often it can still read in this minute, and in `RateLimit-Reset` in how many seconds the next one begins. After that the server answers 429, and `Retry-After` says when to come back. Sending results is never held up. Whatever goes wrong, the answer is `{ "error": "…" }` and says why.

All that a key can read is described in `/v1/openapi.json` of your server, in the form of OpenAPI 3.1. Tools make a client from it, and no key is needed to get it.

For a dashboard or a script that only looks, make a key with `"reads": true`. It sees the runs of its project, and can neither send nor stop one:

```sh
curl https://tests.acme.com/v1/accounts/acme/keys \
  -H "Authorization: Bearer $TOKEN" \
  -d '{ "name": "board", "project": "shop", "reads": true }'
```

`TOKEN` is your own sign-in.

For runs on [machines of the server](#machines-and-limits), it keeps the files of a project for up to 7 days after their last use. An owner can switch that off for each project.

## Runs

With a [key](#projects-and-keys), `everytest check` runs your tests where it is, and sends the run to the server while it goes on:

```sh
EVERYTEST_SERVER=https://tests.acme.com EVERYTEST_KEY=everytest_key_… everytest check
```

At the end it prints the address of the run. The server gets what is in `.everytest/runs`: the steps, the requests, the output and the pictures, with the same [passwords](/docs/failures/) hidden. It also gets your user name on the computer, or at GitHub in its jobs, the branch, the commit and the first line of its message, and the addresses of the repository and the pull request. Unless the tests run [on its machines](#machines-and-limits), it does not get your code. It never gets the files that `--trace` makes, pictures over 4 MB, which the command names, or the name of your computer, and where your project is only if a message says it.

If the server cannot be reached or refuses the key, the command says so, and your tests pass or fail as they would without it. It tries for up to a minute after the last test. `--record false` keeps and sends nothing. Runs with `--on` are only sent if it is `--on everytest`.

To read what became of a run without a browser, such as from a coding agent, give its address to `everytest show`:

```sh
everytest show https://tests.acme.com/runs/r_…
```

It prints what failed, where and why, and how to run it again. It needs `everytest login`, or the same two variables: a key opens the runs of its project, and only goes to the server that `EVERYTEST_SERVER` names.

### From the command line

```sh
everytest cloud runs acme/shop
everytest cloud run r_…
everytest cloud wait r_…
everytest cloud stop r_…
everytest cloud again r_… --failed
```

| | |
|---|---|
| `runs` | The last 20 runs of an account or a project, newest first; `--limit` takes up to 100 |
| `run` | The same as `everytest show`. It takes the id of a run or the address of its page |
| `wait` | Waits until the run is over, and shows it |
| `stop` | Stops the run |
| `again` | Runs the tests of that run again, or with `--failed` only those that failed or did not get their turn. It takes them from the project you are in, as they are now; `--on` says [where to run them](/docs/remote/) |

With `--json` the first four print what the server has. `wait` ends with 0 if the run passed, 1 if it failed, 3 if it was stopped or did not begin, and 4 if nobody can tell, such as when there is no such run. So a script can go on from there:

```sh
everytest cloud wait r_… && ./deploy.sh
```

### From CI without a key

GitHub Actions and GitLab can prove which repository a job belongs to, so you have no secret to keep. Name them in `server.yml`:

```yaml
ci:
  github: { plugin: oidc, service: github }
```

Start the server again, and see with `everytest server check` that it reaches the service.

The project has to be there first: on the page `Projects and keys`, `Make the project` makes one without a key. Then an owner, signed in with `everytest login`, allows the repository once, and says which account gets the runs:

```sh
everytest cloud allow acme/shop-web --to acme
```

If `ci` names several services, `--at github` says which one the repository is on.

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

To see what is allowed, and to take it back, at each service that has a repository of this name:

```sh
everytest cloud allowed --to acme
everytest cloud disallow acme/shop-web --to acme
```

Any job of that repository gets in, on every branch. GitHub gives pull requests from forks no such right, so their tests run and nothing is sent. The first one has to come within 7 days, or an owner allows the repository again. From then on the server knows the repository itself and not only its name: if it is deleted and somebody else takes the name, that one is refused. To allow it again means the repository that has the name now. One that gets another name has to be allowed with that. When a repository is not allowed any more, its jobs stop sending at once.

For a GitLab of your own, add its address as `issuer` to `service: gitlab`. For another service that speaks OpenID Connect, leave `service` out and give its `issuer`, and as `repository` and `id` the fields of its tokens with the name and the unchanging number.

### Tell the pull request

A plugin can tell a pull request how its runs go. Name it under `connections`, with the same name as the service under `ci`, or with that one as `ci`:

```yaml
connections:
  github: { plugin: ./tell-github.mjs }
```

For GitLab there is the plugin `gitlab`. It writes one comment in the merge request, and each run renews it:

```yaml
connections:
  gitlab: { plugin: gitlab, token: { secret: GITLAB_COMMENTS } }
```

The token is a project or group access token with the role *Reporter* and the scope `api`. For a GitLab of your own, add its address as `url`.

> Made after GitLab's documentation and tested with a stand-in, not with GitLab itself yet. Not tried: whether that role is enough, and how the comment looks there.

Only runs of a job that proved its repository are told, and only to pull requests there. A run sent with a key tells none. A plugin of yours has `news` among its `kinds` and gets the action `tell`, with the same message as a [webhook](/docs/webhooks/), one at a time for each pull request and the newest only. What it answers as `kept` it gets again the next time, so that it can renew its comment. The same can come twice, if an answer got lost.

### An issue or an incident while main fails

A plugin can keep something open for as long as a branch fails: an issue in Jira or Linear, or an incident in PagerDuty. Another one writes mails. Name it under `alerts`, with the projects that it is for:

```yaml
alerts:
  jira:
    plugin: jira
    watch: [acme/shop]
    url: https://acme.atlassian.net
    user: tests@acme.com
    token: { secret: JIRA_TOKEN }
    project: SHOP
  linear: { plugin: linear, watch: [acme/shop], key: { secret: LINEAR_KEY }, team: SHOP }
  on-call: { plugin: pagerduty, watch: [acme/shop], key: { secret: PAGERDUTY_KEY } }
  mail:
    plugin: email
    watch: [acme/shop]
    server: smtp.acme.com
    user: tests@acme.com
    password: { secret: MAIL_PASSWORD }
    from: EveryTest <tests@acme.com>
    to: [team@acme.com]
```

The first run that fails opens it, with the failures and the address of the run. Further failures change nothing, and the first run that passes closes it. What somebody closed by hand stays closed until the tests passed and fail again. Only runs of CI on the branch itself count, which is `main` if you give no other `branch`: not those of pull requests, and none that somebody sent without a key.

- **Jira**: the user of the token needs the rights to see the project, create issues there and move them. The issue is a `Task`, or what you give as `type`. It has a label that begins with `everytest-`, by which it is found again.
- **Linear**: the key needs to read and write in the team. `team` is what its issues begin with.
- **PagerDuty**: the key is the integration key of a service, for the Events API v2. In the EU, add `url: https://events.eu.pagerduty.com`.
- **Email**: one mail when the branch begins to fail, and one when it passes again. It goes to port 587 with STARTTLS. With `port: 465`, TLS begins at once. Without TLS it is only sent to a mail server on the same computer.

> Made after the documentation of each service and tested with stand-ins only. Not tried yet:
>
> - Jira: whether these rights are enough, and workflows other than one with a single step to done. If an answer gets lost and the search of Jira is behind, there can be a second issue.
> - Linear: whether it takes the id that the issue is given, and whether such a key is enough.
> - PagerDuty: whether an incident opens and is resolved, and the address for the EU.
> - Email: a mail server with TLS or with a user, and how mail programs show the mails.

A plugin of yours has `alert` among its `kinds` and gets the action `tell` with `is_open`, the same message as a [webhook](/docs/webhooks/), and a `key` that stays the same until it is over. The same can come twice, if an answer got lost, so look for the key before you open something.

### Limits

A run can take up to 256 MB. Deleting a project or a team removes its runs, with their events and pictures, from the server for good. [Backups](#backups) still have them.

With less than 320 MB free on its disk, the server takes no new runs and says why. Those that go on do so until 64 MB are left. Signing in still works then, and so does deleting a project, which makes room again.

## Machines and limits

The server can give a run a machine, take it back afterwards, and count the minutes. A plugin has the machines: [containers on the same computer](#machines-in-containers), [computers of yours over SSH](#machines-over-ssh), [AWS Lambda](#machines-of-aws-lambda), or one that you write.

With a [key](#projects-and-keys) in `EVERYTEST_KEY`, this runs your tests on such a machine:

```sh
everytest check --on everytest
```

It waits until there is a machine, sends your project there, and brings back what the tests leave. As many tests run there at once as it has processors, unless your config or `--workers` says another number. The machine itself tells the server how the run goes, with a key that can only do that and reach the files of its project. So the run goes on when your computer sleeps or loses its connection, and its page shows how it ends; the command names that page when the run begins. What the tests leave is then only brought back if your computer is there again within a minute of the end. A run that is stopped or reaches a limit loses its machine at once, with every file that was not brought back yet. If your [`machines.yml`](/docs/remote/) has a group called `everytest`, that one is used instead.

Each run has a new machine. So that not every file has to be sent each time, the server keeps the files of your project for the next one, and then only gets those whose content changed. It keeps them for up to 7 days after their last use, and removes them with the project. Only runs of the same project can read them. What looks like a secret and is not in Git is never sent.

An owner can switch this off for a project, which also removes what is kept. Each run then gets all files from your computer, as the first one does:

```sh
curl -X PATCH https://tests.acme.com/v1/accounts/acme/projects/shop \
  -H "Authorization: Bearer $TOKEN" \
  -d '{ "keeps_files": false }'
```

```yaml server.yml
machines: { plugin: ./our-machines.mjs }
limits: { minutes: 200, start-minutes: 50, runs: 2, longest: 10, budget: 100, tell: "https://chat.acme.com/hook" }
```

| | |
|---|---|
| `minutes` | How many an account has in a calendar month, by the clock of UTC. Every second counts, and a machine that is paid for by the minute counts at least that long |
| `start-minutes` | The same for somebody whose account at the sign-in service is less than 30 days old. Google and Microsoft do not tell, so there it is the first 30 days on your server |
| `runs` | How many machines the runs of an account have at once, and never more than 100 for one run. Others wait, in the order in which they came |
| `machines` | How many machines are on at once, for all accounts |
| `longest` | How many minutes one run may take; 60 if you say nothing |
| `requests` | How often a [key](#projects-and-keys) may read in a minute; 600 if you say nothing |
| `budget` | What all accounts together may cost in a month, in dollars |
| `tell` | An address that gets `{ "text": "…" }` when 80 % of the budget are used, and when no run gets a machine any more |

Whatever you leave out has no limit, except `longest`. A project and a key can have fewer minutes than their account.

What a run can use at most is set aside before it begins, so runs that come at the same moment cannot pass a limit together. A run that gets no machine did not start, and says why; its tests did not fail. When a limit falls while a run goes on, that run finishes.

A run can have several machines; for now `everytest check --on everytest` uses one. Each counts for itself: eight machines for 20 seconds are 160 seconds. If a limit never allows as many as the run wants, it gets fewer and says why.

Several servers can use the same store, and one of them can stop at any moment: the next one goes on from there. While `everytest check` sends its files to a machine through your server, all of its requests have to reach the same one, so tell a load balancer to keep them together. Machines that the command reaches directly do not need that. Where a server only goes on while it answers, as in a cloud function, add `clock: outside` and have something call `POST /v1/clock` once a minute.

### Machines in containers

Each run gets a new container on the computer of the server, and nothing of it is left afterwards. It needs Docker, and a server that runs [without Docker](#without-docker) itself:

```yaml server.yml
machines: { plugin: containers, image: "mcr.microsoft.com/playwright:v1.66.1-noble", processors: 2, memory: 4 }
limits: { machines: 3 }
```

The image has to have what your tests need, such as Node, browsers and the packages of a project. EveryTest brings itself. Packages that your tests import are not sent either, so install them in the image, where the folders above every project are looked through too:

```docker Dockerfile
FROM mcr.microsoft.com/playwright:v1.66.1-noble
RUN mkdir /packages && cd /packages && npm init --yes && npm install dayjs && ln -s /packages/node_modules /node_modules
```

Every run gets as many processors and GB of memory as you say, so set `machines` to how many of them the computer can carry.

The first run waits until the image is there, which can take minutes. To have it before, run `docker pull` with its name.

Let the user of the server use Docker:

```sh
sudo usermod --append --groups docker everytest
sudo systemctl restart everytest
```

With that the server could do anything on this computer. The runs cannot: they see neither Docker, nor the files of the computer, nor each other. They do reach the network that the computer is in, and what listens there. The tests send what they did to `address`, so the containers have to reach the server there: `localhost` is the container itself. All containers use one Linux kernel, so this is for the code of your team, not for that of strangers.

### Machines over SSH

Computers of your own, such as Macs in the office, take one run at a time each:

```yaml server.yml
machines: { plugin: ssh, hosts: [build-1, "ci@build-2:2222"] }
limits: { machines: 2 }
```

They have Linux or macOS. The server gets to them with a key, which you make once:

```sh
sudo -u everytest ssh-keygen -t ed25519 -N "" -f /var/lib/everytest/.ssh/id_ed25519
sudo cat /var/lib/everytest/.ssh/id_ed25519.pub
```

Put the line that the second command prints into `~/.ssh/authorized_keys` on each computer. Then connect once to each, as in `sudo -u everytest ssh build-1 true`, and say `yes` if it is the right one. Set `machines` to how many there are, so that a run waits until one is free and its minutes do not count yet. `sudo everytest server check` names each computer that cannot be reached, and why; runs go to the others meanwhile.

The computers have to reach the server too, at its `address`, as the tests send what they did there.

Give the runs an account of their own on each computer, one that is no administrator. A run gets an empty home directory there, `~/everytest-run`, and finds the programs that the login shell of the account finds, and the browsers that Playwright installed for it. Packages that your tests import are not sent: install them once in the home directory of the account, such as with `npm install --prefix ~ …`. When it is over, everything that was started with that home directory ends, and it is deleted, also if the server is gone by then.

This keeps things tidy, but it is no wall: a test can do whatever the account may, also change it for the runs that come later. Where that matters, use containers.

### Machines of AWS Lambda

> Made after AWS's documentation and tested with a stand-in, not with AWS itself yet. The recipe for the image is still to come.

The plugin `aws` gives each machine of a run a MicroVM of its own, which ends with the run:

```yaml server.yml
machines:
  plugin: aws
  image: arn:aws:lambda:eu-north-1:123456789012:microvm-image:everytest
  processor: arm64
  memory: 4
  start: 0.0041
  minute: 0.0168
  table: everytest
  region: eu-north-1
```

| | |
|---|---|
| `image` | The MicroVM image that machines start from |
| `image-version` | Which version of it, such as `"2.0"`; the newest that works if you leave it out |
| `processor`, `memory` | What the image was made for: `arm64` or `x64`, and how many GB. A run that wants something else is told that there is none |
| `start`, `minute` | What a start and a minute cost at most, in dollars, for the `budget`. AWS lets a machine use up to four times its size, and bills that |
| `table` | A [DynamoDB table](#dynamodb-and-s3), which can be the one of the storage |

The command connects to the machine itself, with a token of AWS that lets it in for five minutes and is good for this machine only; a connection that is open stays open. The server has to be allowed `lambda:RunMicrovm`, `lambda:GetMicrovm`, `lambda:TerminateMicrovm` and `lambda:CreateMicrovmAuthToken` besides what the table needs. The machines get no role, so nothing on them can use your account.

## Services to sign in with

The `oauth` plugin knows `github`, `gitlab`, `google` and `microsoft`. Register an application there, with this address to come back to, where `github` is the name from your `server.yml`:

```text
https://tests.acme.com/v1/signed-in/github
```

The secret stays out of the file: `{ secret: NAME }` stands for the variable `NAME`, wherever a plugin gets something.

For another service, leave `service` out and say where it is:

```yaml
sign-in:
  acme:
    plugin: oauth
    client-id: everytest
    client-secret: { secret: ACME_SECRET }
    authorize-url: https://id.acme.com/authorize
    token-url: https://id.acme.com/token
    person-url: https://id.acme.com/userinfo
    scope: openid profile
    name: preferred_username
```

Invitations to a team go by `name`, so take a field that no two people share, and not their full name. Everybody whom the service lets in gets an account on this server, so decide there who may use it.

`id` and `name` say which fields of the answer from `person-url` have the person's unchanging number and their name. They are `sub` and `name` if you say nothing. `since` names the field with the day on which they came to the service, for `start-minutes`.

## DynamoDB and S3

Several servers can share what they know when none of them keeps it on its own disk. The plugin `aws` keeps it in a DynamoDB table and the files in an S3 bucket:

```yaml server.yml
storage: { plugin: aws, table: everytest, region: eu-north-1 }
files: { plugin: aws, bucket: acme-everytest, region: eu-north-1 }
```

The credentials come from `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` and `AWS_SESSION_TOKEN`, and from nowhere else. Without `region`, `AWS_REGION` says it. `endpoint` is the address of another server that speaks the same language.

You make both yourself, and nobody else needs to reach them:

- The table has the partition key `group` and the sort key `name`, both of them strings. Turn on its time to live for `expires`.
- The bucket needs a lifecycle rule that deletes what is two days older than `keep-runs`: after 32 days if you say nothing. Let another one delete what begins with `pack/` after 6 days: these are the files of projects, and the server removes them itself unless it is off. If the bucket keeps old versions, let it delete those of `pack/` after a day.
- The server has to be allowed `dynamodb:GetItem`, `dynamodb:Query`, `dynamodb:PutItem` and `dynamodb:DeleteItem` for the table, `s3:ListBucket` and `s3:ListBucketVersions` for the bucket, and `s3:GetObject`, `s3:PutObject` and `s3:DeleteObject` for what is in it, and `s3:DeleteObjectVersion` for `pack/*`, so that the files of a project leave no old versions.

## Versions

Your tests run with the EveryTest that starts them, also on a machine of the server. So a new version of the server changes nothing about them.

A command says which version it is, and a server takes those of at least two releases before its own. One that is older is refused before a machine starts, and says how to update. If the server has something newer, the command says so and goes on. A command that is newer than the server works too; what the server does not know yet, it says.

`GET /v1` answers the `version` of the server and the `oldest` command that it takes.

## Plugins of your own

`storage`, `files`, `sign-in`, `ci` and `machines` take any plugin, by its name or its path. Pictures and other large things are with the storage, unless `files` names another plugin for them. [Write a storage](/docs/write-a-storage/), [Write a way to sign in](/docs/write-a-sign-in/), [Write a way in for CI](/docs/write-a-ci/) and [Write a plugin for machines](/docs/write-a-machines-plugin/) say how. A plugin for machines either says how each is reached, or passes the bytes on itself, which needs one server that is always there. Ours use nothing else.
