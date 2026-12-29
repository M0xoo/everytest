import { test, expect, type Page } from '@playwright/test';

const NAMES = ['focus', 'keydown', 'input', 'change', 'click', 'custom'];

const PAGE = `
  <select id="colour"><option>Red</option><option>Blue</option></select>
  <input id="off" type="checkbox"><input id="on" type="checkbox" checked>
  <input id="text" value="old"><input id="day" type="date"><input id="file" type="file">
  <button id="button">Button</button><p id="mover">Moves the focus</p>`;

test.beforeEach(async ({ page }) => {
  await page.goto(`data:text/html,${encodeURIComponent(PAGE)}`);
  await page.evaluate((names) => {
    const heard: string[] = ((window as any).heard = []);
    for (const name of names) document.addEventListener(name, (event) => heard.push(`${name} ${(event.target as Element).id}`), true);
    document.getElementById('mover')!.onclick = () => document.getElementById('text')!.focus();
  }, NAMES);
});

const actions: Record<string, [(page: Page) => Promise<unknown>, string[]]> = {
  selectOption: [(page) => page.locator('#colour').selectOption('Blue'), ['input colour', 'change colour']],
  check: [(page) => page.locator('#off').check(), ['focus off', 'click off', 'input off', 'change off']],
  uncheck: [(page) => page.locator('#on').uncheck(), ['focus on', 'click on', 'input on', 'change on']],
  fill: [(page) => page.locator('#text').fill('new'), ['focus text', 'input text']],
  'fill a date': [(page) => page.locator('#day').fill('2024-05-06'), ['focus day', 'input day', 'change day']],
  clear: [(page) => page.locator('#text').clear(), ['focus text', 'keydown text', 'input text']],
  press: [(page) => page.locator('#text').press('a'), ['focus text', 'keydown text', 'input text']],
  setInputFiles: [
    (page) => page.locator('#file').setInputFiles({ name: 'a.txt', mimeType: 'text/plain', buffer: Buffer.from('a') }),
    ['input file', 'change file'],
  ],
  click: [(page) => page.locator('#button').click(), ['focus button', 'click button']],
  dispatchEvent: [(page) => page.locator('#button').dispatchEvent('custom'), ['custom button']],
  'dispatchEvent of a change': [(page) => page.locator('#text').dispatchEvent('change'), ['change text']],
  'dispatchEvent that moves the focus': [(page) => page.locator('#mover').dispatchEvent('click'), ['click mover', 'focus text']],
};

for (const [name, [act, expected]] of Object.entries(actions)) {
  test(`a page hears ${name} once`, async ({ page }) => {
    await act(page);
    expect(await page.evaluate(() => (window as any).heard)).toEqual(expected);
  });
}

test('a dialog opened by a choice opens once', async ({ page }) => {
  let dialogs = 0;
  page.on('dialog', (dialog) => {
    dialogs++;
    return dialog.accept();
  });
  await page.evaluate(() => {
    document.getElementById('colour')!.onchange = () => alert('Changed');
  });
  await page.locator('#colour').selectOption('Blue');
  await page.evaluate(() => 0);
  expect(dialogs).toBe(1);
});
