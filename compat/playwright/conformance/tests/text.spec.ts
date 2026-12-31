import { expect, test } from '@playwright/test';

test('a regular expression sees the text as it is', async ({ page }) => {
  await page.setContent(`<ul><li> one  two </li><li>one two</li><li>x\u200by</li></ul>
    <label> Your  name <input id="who" placeholder=" a  b " title=" c  d "></label>`);
  const items = page.locator('li');
  await expect(items.filter({ hasText: /^ one/ })).toHaveCount(1);
  await expect(items.filter({ hasText: /^one two$/ })).toHaveCount(1);
  await expect(items.filter({ hasText: 'one two' })).toHaveCount(2);
  await expect(page.getByText(/^one two$/)).toHaveCount(1);
  await expect(page.getByText(/one  two/)).toHaveCount(1);
  await expect(page.getByText(/^xy$/)).toHaveCount(0);
  await expect(page.getByLabel(/^ Your {2}name $/)).toHaveCount(1);
  await expect(page.getByPlaceholder(/a {2}b/)).toHaveCount(1);
  await expect(page.getByTitle(/^ c/)).toHaveCount(1);
  await expect(items.first()).toHaveText(/^ one {2}two $/);
  await expect(items.first()).not.toHaveText(/^one two$/);
  await expect(items.first()).toContainText(/e {2}t/);
  await expect(items.first()).toHaveText('one two');
});

test('scripts, styles and the title are no text', async ({ page }) => {
  await page.setContent(`<title>sold</title><style>.sold {}</style><div id="shop"><p>Soon</p><script>'sold'</script></div>`);
  await expect(page.getByText('sold')).toHaveCount(0);
  await expect(page.locator('div', { hasText: 'sold' })).toHaveCount(0);
  await expect(page.locator('div:has-text("sold")')).toHaveCount(0);
  await expect(page.locator('#shop')).toHaveText('Soon');
  await expect(page.locator('#shop')).not.toContainText('sold');
  expect(await page.locator('#shop').textContent()).toBe("Soon'sold'");
});

test('selectors that begin at the element they are asked from', async ({ page }) => {
  await page.setContent('<div id="a"><p>1</p><section><p>2</p></section></div><div id="host"></div>');
  await page.evaluate(() => {
    const root = document.querySelector('#host')!.attachShadow({ mode: 'open' });
    root.innerHTML = '<div class="in"><div>deep</div></div>';
  });
  await expect(page.locator('#a').locator('> p')).toHaveText(['1']);
  await expect(page.locator('#a').locator('> p, > section > p')).toHaveText(['1', '2']);
  await expect(page.locator('#host').locator('> div')).toHaveCount(1);
  await expect(page.locator('#host').locator('> div').locator('> div')).toHaveText('deep');
});

test('looks inside the element it is asked from', async ({ page }) => {
  await page.setContent('<div id="host"></div>');
  await page.evaluate(() => {
    const inner = document.querySelector('#host')!.attachShadow({ mode: 'open' }).appendChild(document.createElement('div'));
    inner.attachShadow({ mode: 'open' }).innerHTML = '<label>Name <input class="who"></label><button>Go</button>';
  });
  const inner = page.locator('#host').locator('> div');
  await expect(inner.getByRole('button')).toHaveCount(1);
  await expect(inner.getByText('Go')).toHaveCount(1);
  await expect(inner.getByLabel('Name')).toHaveCount(1);
  await expect(inner.locator('.who')).toHaveCount(1);
  await expect(page.locator('#host').locator('button')).toHaveText('Go');
});

const CHORDS = [
  'ControlOrMeta+A', 'Home', 'End', 'Shift+Home', 'Shift+End', 'Alt+ArrowLeft', 'Alt+ArrowRight', 'Alt+ArrowUp', 'Alt+ArrowDown',
  'Shift+Alt+ArrowLeft', 'Shift+Alt+ArrowUp', 'Shift+Alt+ArrowDown', 'Meta+ArrowLeft', 'Meta+ArrowRight', 'Meta+ArrowUp', 'Meta+ArrowDown',
  'Shift+Meta+ArrowLeft', 'Shift+Meta+ArrowRight', 'Shift+Meta+ArrowUp', 'Shift+Meta+ArrowDown', 'Meta+Backspace', 'Alt+Backspace',
  'Alt+Delete', 'Control+A', 'Control+E', 'Control+B', 'Control+F', 'Control+D', 'Control+H', 'Control+K', 'Control+N', 'Control+P',
  'Control+T', 'Control+ArrowLeft', 'Control+ArrowRight', 'Shift+Control+ArrowLeft', 'Control+Backspace', 'PageUp', 'PageDown', 'Shift+PageUp',
];

test('shortcuts do what the system makes of them', async ({ page }) => {
  await page.setContent('<textarea id="t" rows="6"></textarea>');
  const seen: Record<string, string> = {};
  for (const chord of CHORDS) {
    await page.locator('#t').evaluate((area: HTMLTextAreaElement) => {
      area.value = 'one two\nthree four five\nsix';
      area.focus();
      area.setSelectionRange(14, 14);
    });
    await page.keyboard.press(chord);
    seen[chord] = await page.locator('#t').evaluate((area: HTMLTextAreaElement) => {
      return `${area.selectionStart}-${area.selectionEnd} ${area.selectionStart === area.selectionEnd ? '' : area.selectionDirection} ${area.value}`;
    });
  }
  console.log(JSON.stringify(seen));
});

test('cuts, copies and pastes', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.goto('/form');
  const name = page.getByLabel('Name');
  await name.fill('Ada');
  await name.press('ControlOrMeta+A');
  await name.press('ControlOrMeta+X');
  await expect(name).toHaveValue('');
  await name.press('ControlOrMeta+V');
  await name.press('ControlOrMeta+V');
  await expect(name).toHaveValue('AdaAda');
  await name.press('ControlOrMeta+Z');
  await expect(name).toHaveValue('Ada');
  await name.press('ControlOrMeta+Shift+Z');
  await expect(name).toHaveValue('AdaAda');
});

test('compares the text that is shown when it is asked to', async ({ page }) => {
  await page.setContent(`<style>b { text-transform: uppercase }</style>
    <h1>January<i style="display: none"> 2017</i></h1>
    <ul><li>one<br>two</li><li><b>three</b><i hidden>four</i></li></ul>`);
  const shown = { useInnerText: true };
  await expect(page.locator('h1')).toHaveText('January 2017');
  await expect(page.locator('h1')).toHaveText('January', shown);
  await expect(page.locator('h1')).not.toHaveText('January 2017', shown);
  await expect(page.locator('h1')).not.toContainText('2017', shown);
  await expect(page.locator('h1')).toHaveText(/^January$/, shown);
  await expect(page.locator('h1')).toHaveText('january', { useInnerText: true, ignoreCase: true });
  await expect(page.locator('li')).toHaveText(['one two', 'THREE'], shown);
  await expect(page.locator('li')).toContainText(['two', 'THREE'], shown);
  await expect(page.locator('li')).toHaveText(['onetwo', 'threefour']);
});

test('finds the text of the element that it looks in', async ({ page }) => {
  await page.setContent('<b class="word">No</b><b class="word"><i>Yes</i></b><b class="word">Now <i>and</i> then</b>');
  const words = page.locator('.word');
  await expect(words.getByText('No', { exact: true })).toHaveCount(1);
  await expect(words.getByText('no')).toHaveCount(2);
  expect(await words.getByText('Yes').evaluate((element) => element.nodeName)).toBe('I');
  await expect(words.locator('text=and')).toHaveText('and');
  await expect(page.locator('body').getByText('Now and then')).toHaveClass('word');
  await expect(words.filter({ has: page.getByText('Yes') })).toHaveCount(1);
});

test('fills what can be edited inside a label', async ({ page }) => {
  await page.setContent('<label><input type="checkbox"> <span contenteditable>Yes</span></label><label>Name <b>of</b> <input id="name"></label>');
  await page.getByText('Yes').fill('Sure');
  await expect(page.locator('span')).toHaveText('Sure');
  await page.getByText('of', { exact: true }).fill('Ada');
  await expect(page.locator('#name')).toHaveValue('Ada');
});
