---
title: APIs
description: Send requests to a server and check its answers, without a browser.
short: API
---

## A test

`request` sends requests. It needs no browser:

```ts tests/todos.spec.ts
import { test, expect } from 'everytest';

test('creates and finishes a todo', async ({ request }) => {
  const created = await request.post('/todos', { data: { title: 'Write tests' } });
  expect(created.status()).toBe(201);
  const { id } = await created.json();

  await expect(await request.patch(`/todos/${id}`, { data: { done: true } })).toBeOK();
  expect(await (await request.get(`/todos/${id}`)).json()).toMatchObject({ done: true });
});
```

`toBeOK` is met by every status from 200 to 299. `toMatchObject` ignores the fields you leave out.

## Address and sign-in

Set them once, and have your server started before the tests:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  use: {
    baseURL: 'http://localhost:3000',
    extraHTTPHeaders: { authorization: 'Bearer test-token' },
  },
  webServer: { command: 'npm start', url: 'http://localhost:3000' },
});
```

## Together with a page

In a test with a `page`, `request` can prepare what the page shows. `page.request` also has the cookies of the page:

```ts
test('shows a new todo', async ({ page, request }) => {
  await request.post('/todos', { data: { title: 'Buy milk' } });
  await page.goto('/list');
  await expect(page.getByText('Buy milk')).toBeVisible();
});
```
