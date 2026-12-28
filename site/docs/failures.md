---
title: Read a failure
description: A failure says what happened and what the page looked like at that moment.
---

## What it tells you

```out
getByRole('button', { name: 'Save the order' }).click(): no element matches

Nothing on the page matches. The closest:
  button "Save order"

Errors in the page:
  Failed to load resource: the server responded with a status of 500

The page then: http://localhost/ "Shop"
  main
    heading "Checkout"
    textbox "Email address" [value "a@b.c"]
    button "Save order"
    button "Pay now" [disabled]
```

From top to bottom:

1. The step that failed, as your test says it.
2. The closest matches, when nothing fits.
3. What went wrong in the page itself.
4. The page as text, at the moment of the failure.

You can often fix the cause from this alone, without running anything again.

## The whole story

The report shortens long pages. The whole page and every step are in `.everytest/last-run.json`.

> What is typed into password fields is left out of the page.
