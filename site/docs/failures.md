---
title: Read a failure
description: A failure says what happened and what the page looked like at that moment.
---

## What it tells you

```out
✗ checkout.spec.ts:3 › saves the order

  TimeoutError: page.getByRole('button', { name: 'Save the order' }).click(): no element matches

  at checkout.spec.ts:5:62
       3 | test('saves the order', async ({ page }) => {
       4 |   await page.goto('/checkout');
  >    5 |   await page.getByRole('button', { name: 'Save the order' }).click();
         |                                                              ^
       6 | });

  Nothing on the page matches. The closest:
    button "Save order"

  What happened:
    ✓ page.goto('/checkout') 12ms
    ✗ page.getByRole('button', { name: 'Save the order' }).click() 1.2s

  Errors in the page:
    Failed to load resource: the server responded with a status of 500 (Internal Server Error) (http://localhost:3000/api/cart)

  The page then: http://localhost:3000/checkout "Shop"
    main
      heading "Checkout"
      textbox "Email address" [value "a@b.c"]
      button "Save order"
      button "Pay now" [disabled]

  Run it again: everytest check checkout.spec.ts:3
```

From top to bottom:

1. The step that failed, and where it is in your test.
2. The closest matches, when nothing fits.
3. Every step so far, with how long it took.
4. What went wrong in the page itself.
5. The page as text, at the moment of the failure. A terminal shows its screen, an app what is on the phone. If the page did not load, it says which address, why, and which step asked for it. If there is no picture of the failure, as the page showed a dialog or was not drawn in time, it says that too.
6. The command that runs only this test, and [carries on](/docs/carry-on/) after your fix. If you ran it with other options, repeat those too.

You can often fix the cause from this alone, without running anything again.

## The whole story

The report shortens long pages. The whole page and every step are in `.everytest/last-run.json`.

> What is typed into password fields is left out of the page.

## Set a flaky test aside

A test that fails now and then can wait for its repair without failing every run. Name it in `everytest.aside.json`, next to your config:

```json everytest.aside.json
[
  {
    "test": "tests/shop.spec.ts › signed in › keeps the session",
    "why": "The greeting comes late",
    "until": "2027-01-12"
  }
]
```

- It still runs, and its failure is still reported. The run passes without it.
- `test` is its file and its titles. The run says `file:line › titles`: leave out the line.
- `why` and `until` are required. After that day, in UTC, a failure counts again.
- Add `"project": "phone"` to set it aside in one project only.
- The `github` report warns about it, `json` says `expected`, and `junit` says `skipped`, with the reason and the failure.

> Tests that need it, such as those after it in a serial block, do not run when it fails. That still fails the run.
