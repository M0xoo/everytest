// The audit itself: for each kind of fault a page that has it, and one that looks alike and is as it should be.
import { expect, test } from 'everytest';
import { audit } from '../audit';

const WORD = 'Avery'.repeat(24);
const LINE = 'A sentence that is longer than the place it was given on this page';
const card = 'width: 300px; padding: 16px; background: #eee; border-radius: 8px';

const dots = (good: string, bad: string) => `<style>i { display: inline-block; width: 10px; height: 10px; background: #080 } .b { background: #b00 }</style><ul>${[good, bad, good, bad].map((said, at) => `<li><i class="${at % 2 ? 'b' : ''}"></i> Order${said}</li>`).join('')}</ul>`;

/** A rule, what the page with the fault and the one without are made of. */
const PAGES: [rule: string, what: string, bad: string, good: string][] = [
  ['sticks out', 'a long word in a card', `<div style="${card}"><p>The test looks for the button “${WORD}”.</p></div>`, `<div style="${card}"><p style="overflow-wrap: anywhere">The test looks for the button “${WORD}”.</p></div>`],
  ['sticks out', 'a long word beside nothing', `<ol style="width: 300px; list-style: none"><li>${WORD}</li></ol>`, `<ol style="width: 300px; list-style: none"><li><pre style="overflow: auto">${WORD}</pre></li></ol>`],
  ['sticks out', 'a cell', `<table style="table-layout: fixed; width: 300px"><tr><td>${WORD}</td><td></td></tr></table>`, `<table style="width: 300px"><tr><td>Avery</td><td>1</td></tr></table>`],
  ['sticks out', 'a button in a panel', `<div style="${card}"><button style="width: 360px">Pay now</button></div>`, `<div style="${card}"><button style="width: 330px; margin: 0 -16px">Pay now</button></div>`],
  ['sticks out', 'a button that is too low', `<button style="height: 24px; border: 0; background: #17191d; color: #fff; font-size: 30px; line-height: 1.5">All 30</button>`, `<button style="min-height: 24px; border: 0; background: #17191d; color: #fff; font-size: 30px; line-height: 1.5">All 30</button>`],
  ['sticks out', 'a card that is too low', `<div style="${card}; height: 40px"><p>${LINE} ${LINE}</p></div>`, `<div style="${card}; min-height: 40px"><p>${LINE} ${LINE}</p></div>`],
  ['cut off', 'a line with an ellipsis', `<p style="width: 200px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis">${LINE}</p>`, `<p title="${LINE}" style="width: 200px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis">${LINE}</p>`],
  ['cut off', 'an ellipsis that is pointed at', `<style>p { width: 200px; overflow: hidden; white-space: nowrap } p:hover { color: #222 }</style><p>${LINE}</p>`, `<style>p { width: 200px; overflow: hidden; white-space: nowrap } p:hover { white-space: normal }</style><p>${LINE}</p>`],
  ['cut off', 'two lines of one element', `<p style="width: 200px; overflow: hidden; white-space: nowrap">${LINE}<br>And ${LINE}</p>`, `<p style="width: 200px">${LINE}<br>And ${LINE}</p>`],
  ['cut off', 'a page that hides what is too wide', `<style>body { overflow-x: clip }</style><p style="white-space: nowrap; width: 6000px">${LINE.repeat(9)}</p>`, `<style>body { overflow-x: clip }</style><p>${LINE.repeat(9)}</p>`],
  ['cut off', 'a box with a fixed height', `<div style="height: 30px; width: 200px; overflow: hidden"><p>${LINE}</p></div>`, `<div style="height: 30px; width: 200px; overflow: auto"><p>${LINE}</p></div>`],
  ['cut off', 'a name squeezed to nothing', '<p title="Orders" style="width: 4px; overflow: hidden">Orders</p>', '<p title="Orders" style="width: 40px; overflow: hidden">Orders</p>'],
  ['cut off', 'a number', '<p title="1234567" style="width: 30px; overflow: hidden">1234567</p>', '<p style="width: 90px; overflow: hidden">1234567</p>'],
  ['word broken', 'a name in a narrow column', '<p style="width: 50px; overflow-wrap: anywhere">Tinmug shop</p>', '<p style="width: 90px; overflow-wrap: anywhere">Tinmug shop</p>'],
  ['word broken', 'a word beside one that fills the window', '<p style="width: 60px; font-size: 40px; overflow-wrap: anywhere">Orders</p>', '<p style="width: 1050px; font-size: 200px; overflow-wrap: anywhere">reuseExistingServer</p>'],
  ['word broken', 'a word after a sign', '<p style="width: 40px; overflow-wrap: anywhere">?token=</p>', '<p style="width: 70px; overflow-wrap: anywhere">after ?token=</p>'],
  ['colour alone', 'dots', dots('', ''), dots(' passed', ' failed')],
  ['cut off', 'the hint of a field', '<input aria-label="Runs" placeholder="Find a run of this project" style="width: 80px">', '<input aria-label="Runs" placeholder="Find a run of this project" style="width: 300px">'],
  ['cut off', 'the choice of a list', '<select aria-label="Branch" style="width: 80px"><option>All branches of this project</option></select>', '<select aria-label="Branch"><option>All branches of this project</option></select><select aria-label="Project" style="width: 900px; font-size: 100px"><option>All branches of this project</option></select>'],
  ['on top of each other', 'two texts at one place', '<p style="margin: 0">Total of the order</p><p style="margin: -14px 0 0">Delivery is free</p>', '<p style="margin: 0; line-height: 1">Total of the order</p><p style="margin: 0; line-height: 1">Delivery is free</p>'],
  ['on top of each other', 'a menu', '<p>Total of the order</p><div style="position: absolute; top: 14px">Delivery is free</div>', '<p>Total of the order</p><div role="menu" style="position: absolute; top: 14px; background: #fff; border: 1px solid">Delivery is free</div>'],
  ['on top of each other', 'a list that is scrolled', '<p style="margin: 0">Total of the order</p><div style="height: 20px; display: flex; flex-direction: column-reverse"><p style="margin: 0; flex: none">Delivery is free</p><p style="margin: 0; flex: none">Paid by card</p></div>', '<p style="margin: 0">Total of the order</p><div style="overflow: auto; height: 20px; display: flex; flex-direction: column-reverse"><p style="margin: 0; flex: none">Delivery is free</p><p style="margin: 0; flex: none">Paid by card</p></div>'],
  ['scrolls sideways', 'something wide', '<div style="width: 2000px; background: #eee">Orders</div>', '<div style="overflow: auto"><div style="width: 2000px; background: #eee">Orders</div></div>'],
  ['outside the window', 'a button beyond the edge', '<style>html { overflow-x: hidden }</style><button style="position: absolute; left: 1390px; width: 100px">Pay now</button>', '<div style="overflow: auto"><div style="width: 2000px"><button style="margin-left: 1500px">Pay now</button></div></div>'],
  ['outside the window', 'a link to the content', '<a href="/orders" style="position: absolute; top: -40px">All orders</a>', '<a href="#main" style="position: absolute; top: -40px">Skip to the content</a><main id="main">Orders</main>'],
  ['outside the window', 'a list that stays and is higher than the window', `<div style="height: 9000px"><ul style="position: fixed; top: 0">${'<li><a href="/orders">Orders</a></li>'.repeat(60)}</ul></div>`, `<div style="height: 9000px"><ul style="position: sticky; top: 0">${'<li><a href="/orders">Orders</a></li>'.repeat(60)}</ul></div>`],
  ['covered', 'a button under a bar', '<button>Pay now</button><div style="position: absolute; inset: 0; opacity: .01; background: #fff"></div>', '<button>Pay now</button><div style="position: absolute; inset: 0; pointer-events: none"></div>'],
  ['focus is not seen', 'no outline', '<style>button:focus { outline: 0 }</style><button>Pay now</button>', '<style>button:focus { outline: 0; box-shadow: 0 0 0 3px #06c }</style><button>Pay now</button>'],
  ['focus is not seen', 'a faint outline', '<style>button:focus { outline: 2px solid #ddd }</style><button>Pay now</button>', '<button>Pay now</button>'],
  ['focus is not seen', 'an outline over a dark box', ...(['#17191d', '#eff1f4'].map(colour => `<style>button:focus { outline: 2px solid ${colour}; outline-offset: 3px }</style><div style="position: relative; margin-top: 900px"><div style="height: 90px; background: #17191d"></div><button style="position: absolute; left: 20px; top: 20px">Copy</button></div>`) as [string, string])],
  ['too little contrast', 'grey on white', '<p style="color: #999">Total of the order</p>', '<p style="color: #666">Total of the order</p><button disabled>Pay now</button>'],
  ['too little contrast', 'grey in the dark', '<style>:root { color-scheme: dark; background: #17191d }</style><p style="color: #555">Total</p>', '<style>:root { color-scheme: dark; background: #17191d }</style><p style="color: #aaa">Total</p>'],
  ['too little contrast', 'a mark', '<p style="background: #17191d; color: #0b4a30">✓</p>', '<p style="background: #17191d; color: #5fd699">✓</p>'],
  ['picture missing', 'a picture that does not come', '<img src="data:image/png;base64,AAAA" alt="The screen">', '<img src="data:image/svg+xml,<svg xmlns=\'http://www.w3.org/2000/svg\' width=\'9\' height=\'9\'/>" alt="The screen">'],
];

for (const [rule, what, bad, good] of PAGES) {
  test(`${rule}: ${what}`, async ({ page }) => {
    await page.setViewportSize({ width: 1400, height: 700 });
    const faults = async (body: string) => {
      await page.setContent(`<!doctype html><html lang="en"><title>Orders</title><body style="font: 16px sans-serif">${body}`);
      return await audit(page);
    };
    const [first, ...more] = await faults(bad);
    expect(first).toContain(`${rule}: `);
    expect(more).toEqual([]);
    expect(await faults(good)).toEqual([]);
  });
}

test('a page that changed is looked at anew', async ({ page }) => {
  await page.setContent(`<!doctype html><style>p, h1 { width: 200px; overflow: hidden; white-space: nowrap }</style><h1>${LINE}</h1><p>And ${LINE}</p>`);
  expect(await audit(page)).toHaveLength(2);
  await page.locator('h1').evaluate(element => { element.style.whiteSpace = 'normal'; });
  expect(await audit(page)).toEqual([expect.stringContaining('cut off: p ')]);
});
