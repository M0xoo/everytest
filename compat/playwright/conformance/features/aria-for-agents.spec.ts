import { expect, test } from '@playwright/test';

const lines = (text: string) => text.replace(/^\n/, '').replace(/\n *$/, '').replace(/^ {4}/gm, '');

const SHOP = `<h1>Shop</h1>
  <ul aria-label="offers"><li>One <b>two</b></li><li><a href="/x">Link</a></li></ul>
  <label>Name <input value=hey required placeholder=who></label><input aria-invalid=true aria-label=bad>
  <div style="cursor:pointer"><span>Click</span> me</div><div aria-hidden=true>Seen <button>unheard</button></div>
  <div style="display:none">gone</div><button style="pointer-events:none">No clicks</button>
  <button aria-label="Save"><span>Save</span></button><div><div><div>deep</div></div></div><p>y</p>`;

test('shows an agent what it can use, with references', async ({ page }) => {
  await page.setContent(SHOP);
  expect(await page.ariaSnapshot({ mode: 'ai' })).toBe(lines(`
    - generic [active] [ref=e1]:
      - heading "Shop" [level=1] [ref=e2]
      - list "offers" [ref=e3]:
        - listitem [ref=e4]: One two
        - listitem [ref=e5]:
          - link "Link" [ref=e6] [cursor=pointer]:
            - /url: /x
      - generic [ref=e7]:
        - text: Name
        - textbox "Name" [required] [ref=e8]:
          - /placeholder: who
          - text: hey
      - textbox "bad" [invalid] [ref=e9]
      - generic [ref=e10] [cursor=pointer]: Click me
      - generic [aria-hidden] [ref=e11]:
        - text: Seen
        - button [ref=e12]: unheard
      - button "No clicks"
      - button "Save" [ref=e13]
      - generic [ref=e14]: deep
      - paragraph [ref=e17]: "y"
  `));
  await expect(page.getByRef('e8')).toHaveValue('hey');
  await page.getByRef('e8').fill('you');
  await expect(page.locator('aria-ref=e8')).toHaveValue('you');
  await expect(page.getByRef('e99')).toHaveCount(0);
  expect(await page.locator('ul').ariaSnapshot({ mode: 'ai' })).toContain('- list "offers" [ref=e3]:');
});

test('shows only so deep, and where', async ({ page }) => {
  await page.setContent(SHOP);
  expect(await page.locator('ul').ariaSnapshot({ depth: 1 })).toBe('- list "offers":\n  - listitem: One two\n  - listitem');
  expect(await page.getByRole('heading').ariaSnapshot({ boxes: true })).toMatch(/^- heading "Shop" \[level=1\] \[box=8,\d+,1264,\d+\]$/);
});

test('answers with a tree', async ({ page }) => {
  await page.setContent(SHOP);
  expect(await page.locator('ul').ariaSnapshotJSON()).toEqual([
    { role: 'list', name: 'offers', children: [
      { role: 'listitem', text: 'One two' },
      { role: 'listitem', children: [{ role: 'link', name: 'Link', url: '/x' }] },
    ] },
  ]);
  const [body] = (await page.ariaSnapshotJSON({ mode: 'ai', depth: 1 })) as any[];
  expect(body).toMatchObject({ role: 'generic', active: true, ref: 'e1' });
  expect(body.children[1]).toEqual({ role: 'list', name: 'offers', ref: 'e3' });
  expect(body.children.find((child: any) => child.ariaHidden)).toEqual({ role: 'generic', ariaHidden: true, ref: 'e11' });
});

test('shows what is in frames', async ({ page }) => {
  await page.setContent(`<p>out</p><iframe srcdoc="<h1>In</h1><button>B</button><iframe srcdoc='<button>C</button>'></iframe>"></iframe>`);
  await page.frameLocator('iframe').frameLocator('iframe').getByRole('button').waitFor();
  expect(await page.ariaSnapshot({ mode: 'ai' })).toBe(lines(`
    - generic [active] [ref=e1]:
      - paragraph [ref=e2]: out
      - iframe [ref=e3]:
        - /baseURI: about:blank
        - generic [ref=f1e1]:
          - heading "In" [level=1] [ref=f1e2]
          - button "B" [ref=f1e3]
          - iframe [ref=f1e4]:
            - /baseURI: about:blank
            - button "C" [ref=f2e2]
  `));
  await expect(page.getByRef('f1e3')).toHaveText('B');
  await expect(page.getByRef('f2e2')).toHaveText('C');
  expect(await page.ariaSnapshot()).toBe('- paragraph: out\n- iframe');
});

test('knows roles by the rules', async ({ page }) => {
  await page.setContent(`<table><tr><th>A</th><th>B</th></tr><tr><th>r</th><td>1</td></tr></table>
    <ul role=none><li>loose</li></ul><ul role=presentation aria-label=kept><li>held</li></ul><div role="nonsense button">odd</div>
    <button role=presentation>still</button><article><header>in</header></article><header>top</header><p aria-label=no>text</p>
    <details><summary>closed</summary>hidden</details>`);
  expect(await page.ariaSnapshot()).toBe(lines(`
    - table:
      - rowgroup:
        - row "A B":
          - columnheader "A"
          - columnheader "B"
        - row "r 1":
          - rowheader "r"
          - cell "1"
    - text: loose
    - list "kept": held
    - button "odd"
    - button "still"
    - article: in
    - banner: top
    - paragraph: text
    - group: closed
  `));
  await expect(page.getByRole('rowheader')).toHaveText('r');
  await expect(page.getByRole('paragraph', { name: 'no' })).toHaveCount(0);
});
