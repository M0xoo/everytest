---
title: E-mail
description: Catch the mails your app sends, read them, and follow their links.
short: E-mail
---

## A test

```ts tests/sign-up.spec.ts
import { test, expect } from 'everytest';

test('sends a mail with a link', async ({ mail, terminal }) => {
  const env = { MAIL: await mail.address() };
  await terminal.run(`printf 'Subject: Welcome\\n\\nGo to https://example.com/in?code=42.\\n' | curl -s "$MAIL" --mail-from shop@example.com --mail-rcpt ada@example.com --upload-file -`, { env });
  await expect(mail.to('ada@example.com')).toContainMessage({ subject: 'Welcome' });
  expect(await mail.to('ada@example.com').link()).toBe('https://example.com/in?code=42');
});
```

Every test gets a mail server of its own, inside EveryTest. There is nothing to install, and no mail is delivered to anybody.

With a page, the link can be opened at once:

```ts
await page.getByRole('button', { name: 'Sign up' }).click();
await page.goto(await mail.to('ada@example.com').link());
```

## Point your app to it

`await mail.address()` is where your app has to send to, such as `smtp://127.0.0.1:52811`. An app that signs in can use any name and any password. There is no TLS.

An app that was started before the test needs a port that is always the same:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  use: { mailOptions: { port: 1025 } },
});
```

All tests share that server. A test sees the mails that came since it began, also those of the tests at its side, so use another address in each: `mail.to('ada@example.com')`.

## Read

| | |
|---|---|
| `mail.to(address)` | The mails to an address, also if it was only in `Bcc` |
| `mail.to()` | All mails |
| `link()` | Waits for a mail with a link, and answers where it leads. `link('confirm')` or `link(/confirm/)` takes one that has this. The newest mail comes first |
| `messages()` | `{ from, to, subject, text, html, links, attachments }` of each |
| `count()` | How many there are |

`text` is there for a mail that has only HTML too. An attachment has a `name` and a `size`.

## Check

| | |
|---|---|
| `toHaveCount(number)` | There are so many mails |
| `toBeEmpty()` | There is none |
| `toHaveMessages(list)` | The mails have these fields, in this order |
| `toContainMessage(fields)` | One of them has these fields. Each can be a text or a regular expression |

A check waits until your app has sent the mail, and goes on as soon as it has come.
