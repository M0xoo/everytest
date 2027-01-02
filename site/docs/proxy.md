---
title: Behind a proxy
description: Install and run EveryTest in a network that only lets you out through a proxy, or that has certificates of its own.
---

> This is not in a release yet. What is described here works, and can still change.

EveryTest takes the proxy from the same variables as `curl` and `git`. It does not read the one in the system settings of macOS and Windows.

```sh
export HTTPS_PROXY=http://proxy.acme.com:8080
export NO_PROXY=.acme.com
```

| | |
|---|---|
| `HTTPS_PROXY` | The proxy for `https://` addresses. With a name and a password: `http://ada:secret@proxy.acme.com:8080` |
| `HTTP_PROXY` | The same for `http://` addresses |
| `NO_PROXY` | What to call directly, separated by commas. `.acme.com` is every name that ends so |

Addresses of this computer, such as `localhost` and `127.0.0.1`, never go through a proxy.

## Install

On macOS and Linux, set `HTTPS_PROXY` and use [the usual line](/docs/#install).

Windows PowerShell 5.1 does not read `HTTPS_PROXY`, so tell it where the installer is fetched. The installer then reads the variable:

```powershell
$env:HTTPS_PROXY = 'http://proxy.acme.com:8080'
irm -Proxy $env:HTTPS_PROXY https://everytest.dev/install.ps1 | iex
```

`npx playwright install`, which downloads browsers, reads `HTTPS_PROXY` too.

## The app under test

The variables are for EveryTest itself, not for your tests: `request` calls the app directly, and the browser of a `page` has its own rules. If the app can only be reached through a proxy, name it in the config. Then both use it, whoever starts the run:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  use: {
    proxy: { server: 'http://proxy.acme.com:8080', bypass: 'localhost,.acme.com' },
  },
});
```

## Certificates of your company

EveryTest trusts what the computer trusts. Once your company's certificate is in the keychain of macOS, in the certificates of Windows or in those of your Linux, there is nothing to set.

On Linux, a file can take their place, for example in a container:

```sh
export SSL_CERT_FILE=/etc/ssl/acme.pem
```

It replaces the others, so put all that you need into it. On macOS and Windows only the plugins for MongoDB, MySQL and RabbitMQ read it.

Browsers decide for themselves whom they trust. For an app with a certificate that the browser refuses, set `ignoreHTTPSErrors: true` under `use`.

Some proxies open encrypted connections and sign them with the company's certificate. On Linux, the installer, `request`, a `page` with `ignoreHTTPSErrors` and `--on` a machine with another processor were tried behind one. macOS and Windows were not.

## Your own server

[Your server](/docs/server/) reads the same variables from its own environment. [Webhooks](/docs/webhooks/#addresses-in-your-own-network) do not go through the proxy unless you set `private-webhooks: true`: the server must see for itself that an address is not inside your network.
