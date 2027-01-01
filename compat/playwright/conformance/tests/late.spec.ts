import { test, expect, type Locator } from '@playwright/test';

// Pages often show an element first, and give it its value, its place and its listeners when it is drawn. What a test does
// after it saw the element comes on top of that.
type Case = { html: string; late: string; act: (target: Locator) => Promise<unknown>; left: string; is: unknown };

const input = '<input id="target">';
const box = '<input id="target" type="checkbox">';
const twoInputs = `${input}<input id="other">`;
const place = '<button id="target">Go</button><div id="goal" style="height: 40px">Here</div>';
const choice = '<select id="target"><option>a</option><option>b</option><option>c</option></select>';

const cases: Record<string, Case> = {
  fill: { html: input, late: 'target.value = "365"', act: (target) => target.fill('30'), left: 'target.value', is: '30' },
  'fill of a date': {
    html: '<input id="target" type="date">', late: 'target.value = "2020-02-02"',
    act: (target) => target.fill('2021-03-03'), left: 'target.value', is: '2021-03-03',
  },
  clear: { html: input, late: 'target.value = "365"', act: (target) => target.clear(), left: 'target.value', is: '' },
  press: { html: twoInputs, late: 'other.focus()', act: (target) => target.press('a'), left: '[target.value, other.value]', is: ['a', ''] },
  type: { html: twoInputs, late: 'other.focus()', act: (target) => target.type('ab'), left: '[target.value, other.value]', is: ['ab', ''] },
  pressSequentially: {
    html: twoInputs, late: 'other.focus()', act: (target) => target.pressSequentially('ab'), left: '[target.value, other.value]', is: ['ab', ''],
  },
  selectText: {
    html: input, late: 'target.value = "365"',
    act: async (target) => { await target.selectText(); await target.page().keyboard.press('Delete'); },
    left: 'target.value', is: '',
  },
  check: { html: box, late: 'target.checked = true', act: (target) => target.check(), left: 'target.checked', is: true },
  uncheck: { html: box, late: 'target.checked = true', act: (target) => target.uncheck(), left: 'target.checked', is: false },
  setChecked: { html: box, late: 'target.checked = true', act: (target) => target.setChecked(true), left: 'target.checked', is: true },
  selectOption: { html: choice, late: 'target.value = "c"', act: (target) => target.selectOption('b'), left: 'target.value', is: 'b' },
  setInputFiles: {
    html: '<input id="target" type="file">', late: 'target.onchange = () => (target.title = target.files[0].name)',
    act: (target) => target.setInputFiles({ name: 'a.txt', mimeType: 'text/plain', buffer: Buffer.from('a') }), left: 'target.title', is: 'a.txt',
  },
  click: {
    html: place, late: 'target.style.marginTop = "300px"; target.onclick = () => (target.title += "clicked")',
    act: (target) => target.click(), left: 'target.title', is: 'clicked',
  },
  hover: {
    html: place, late: 'target.style.marginTop = "300px"; target.onmouseenter = () => (target.title += "entered")',
    act: (target) => target.hover(), left: 'target.title', is: 'entered',
  },
  dragTo: {
    html: place, late: 'goal.style.marginTop = "300px"; goal.onmouseup = () => (goal.title += "dropped")',
    act: (target) => target.dragTo(target.page().locator('#goal')), left: 'goal.title', is: 'dropped',
  },
  dispatchEvent: {
    html: place, late: 'target.onclick = () => (target.title += "clicked")', act: (target) => target.dispatchEvent('click'), left: 'target.title', is: 'clicked',
  },
};

for (const [name, { html, late, act, left, is }] of Object.entries(cases)) {
  test(`${name} comes after what the page does when it is drawn`, async ({ page }) => {
    await page.goto('/');
    await page.evaluate(({ html, late }) => {
      document.body.innerHTML = '';
      const show = () => {
        document.body.innerHTML = html;
        requestAnimationFrame(() => (0, eval)(late));
      };
      // An idle page is drawn at once. Right after it was drawn, the next time is a while away.
      setTimeout(() => requestAnimationFrame(() => setTimeout(show)), 150);
    }, { html, late });
    const target = page.locator('#target');
    await expect(target).toBeVisible();
    await act(target);
    // what the page does later would show, too
    await page.waitForTimeout(100);
    expect(await page.evaluate(left)).toEqual(is);
  });
}
