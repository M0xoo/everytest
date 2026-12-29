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
5. The page as text, at the moment of the failure. A terminal shows its screen, an app what is on the phone.
6. The command that runs only this test, and [carries on](/docs/carry-on/) after your fix. If you ran it with other options, repeat those too.

You can often fix the cause from this alone, without running anything again.

## The whole story

The report shortens long pages. The whole page and every step are in `.everytest/last-run.json`.

> What is typed into password fields is left out of the page.
