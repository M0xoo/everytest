import { expect, test } from '@playwright/test';

const PAGE = `
  <h2>Orders: 2</h2>
  <nav><a href="/new">New <b>order</b></a> <a href="/all" aria-expanded="true">All</a></nav>
  <ul>
    <li>Tea <span>x 2</span></li>
    <li><label><input type="checkbox" checked> Paid</label></li>
    <li><input type="checkbox" aria-label="Sent"></li>
  </ul>
  <button disabled>Remove</button>
  <button aria-pressed="mixed">Bold</button>
  <input aria-label="Search" placeholder="All orders" value="tea">
  <select aria-label="Sort"><option>Date</option><option selected>Price</option></select>
  <div>Total <i>12</i></div><p hidden>Nothing</p>`;

test.beforeEach(({ page }) => page.setContent(PAGE));

test('writes what is on the page', async ({ page }) => {
  expect(await page.locator('body').ariaSnapshot()).toBe(`- 'heading "Orders: 2" [level=2]'
- navigation:
  - link "New order":
    - /url: /new
  - link "All" [expanded]:
    - /url: /all
- list:
  - listitem: Tea x 2
  - listitem:
    - checkbox "Paid" [checked]
    - text: Paid
  - listitem:
    - checkbox "Sent"
- button "Remove" [disabled]
- button "Bold" [pressed=mixed]
- textbox "Search":
  - /placeholder: All orders
  - text: tea
- combobox "Sort":
  - option "Date"
  - option "Price" [selected]
- text: Total 12`);
});

test('compares the parts that are given', async ({ page }) => {
  const body = page.locator('body');
  await expect(body).toMatchAriaSnapshot(`
    - heading [level=2]
    - list:
      - listitem: /Tea/
      - listitem:
        - checkbox "Paid" [checked]
    - button "Remove" [disabled]
  `);
  await expect(body).toMatchAriaSnapshot(`- listitem: Tea x 2`);
  await expect(body).toMatchAriaSnapshot(`
    - link /New/:
      - /url: /new
  `);
  await expect(body).not.toMatchAriaSnapshot(`- checkbox "Sent" [checked]`);
  await expect(body).not.toMatchAriaSnapshot(`- heading [level=3]`);
  await expect(body).toMatchAriaSnapshot(`- 'heading "Orders: 2"'`);
});

test('compares children as strictly as asked', async ({ page }) => {
  const nav = page.locator('nav');
  await expect(nav).toMatchAriaSnapshot(`
    - navigation:
      - link "All"
  `);
  await expect(nav).not.toMatchAriaSnapshot(`
    - navigation:
      - /children: equal
      - link "All"
  `);
  await expect(nav).toMatchAriaSnapshot(`
    - navigation:
      - /children: equal
      - link "New order"
      - link "All"
  `);
});

test('says which snapshot does not match', async ({ page }) => {
  await expect(page.locator('ul')).toMatchAriaSnapshot(`- listitem: Coffee`, { timeout: 200 });
});

test('presses modifiers as keys while it clicks', async ({ page }) => {
  await page.setContent(`<button>Go</button><script>
    window.seen = [];
    for (const type of ['keydown', 'mousedown', 'click', 'keyup'])
      addEventListener(type, (e) => seen.push([type, e.key ?? '', e.shiftKey, e.altKey].join(' ')), true);
  </script>`);
  await page.getByRole('button').click({ modifiers: ['Shift'] });
  await page.keyboard.down('Alt');
  await page.getByRole('button').click({ modifiers: ['Shift'] });
  await page.getByRole('button').click();
  await page.keyboard.up('Alt');
  expect(await page.evaluate(() => (window as any).seen)).toEqual([
    'keydown Shift true false', 'mousedown  true false', 'click  true false', 'keyup Shift false false',
    'keydown Alt false true',
    'keyup Alt false false', 'keydown Shift true false', 'mousedown  true false', 'click  true false',
    'keydown Alt true true', 'keyup Shift false true',
    'mousedown  false true', 'click  false true', 'keyup Alt false false',
  ]);
});
