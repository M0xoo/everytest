import { test, expect } from '@playwright/test';

test.beforeEach(async ({ page }) => {
  await page.setContent(`
    <style>#grid { position: absolute; top: 300px; left: 100px } #grid i { position: absolute; width: 20px; height: 20px }</style>
    <table id="one"><tr><th>A</th><th>B</th></tr><tr><td>Milk, 2</td><td>Bread</td></tr></table>
    <table id="two"><tr><td>Milk</td><td hidden>Secret</td></tr></table>
    <ul><li class="done">Buy <b>milk</b></li><li>Buy bread <button>Go</button></li><li><script>milk</script></li></ul>
    <div id="grid"><i id="center" style="left:50px;top:50px">c</i><i id="left" style="left:0;top:50px">l</i>
      <i id="right" style="left:100px;top:50px">r</i><i id="far" style="left:300px;top:50px">f</i><i id="under" style="left:50px;top:100px">u</i></div>`);
});

const FOUND: [string, string[]][] = [
  ['table:first-of-type > tbody > :nth-match(tr, 2) > td:nth-child(1)', ['Milk, 2']],
  [':nth-match(td, 3)', ['Milk']],
  [':nth-match(:text("milk"), 2)', ['Milk']],
  ['td:text-is("Milk")', ['Milk']],
  ["tr td:text-is('Milk, 2') + td", ['Bread']],
  ['td:text("milk")', ['Milk, 2', 'Milk']],
  ['td:text-matches("^m.*2$", "i")', ['Milk, 2']],
  ['li:has-text("milk") > b', ['milk']],
  ['li:has(button:text("Go"))', ['Buy bread Go']],
  ['li:not(:has-text("bread")):not(.done)', ['milk']],
  ['td:visible', ['Milk, 2', 'Bread', 'Milk']],
  ['#two td:not(:visible)', ['Secret']],
  ['th:text("a"), td:has-text("bread")', ['A', 'Bread']],
  [':is(th, td):text-is("B") >> xpath=..', ['AB']],
  ['i:right-of(#center)', ['r', 'f']],
  ['i:left-of(#center)', ['l']],
  ['i:below(#center) >> nth=0', ['u']],
  ['i:near(#center, 40)', ['l', 'r', 'u']],
];

for (const [selector, texts] of FOUND) {
  test(`finds ${selector}`, async ({ page }) => {
    const found = await page.locator(selector).allTextContents();
    expect(selector.includes('near') ? found.sort() : found).toEqual(texts);
  });
}

test('selectors that are none', async ({ page }) => {
  await expect(page.locator('a:has-text("b"').count()).rejects.toThrow();
  await expect(page.locator('a:nothing("b")').count()).rejects.toThrow();
});
