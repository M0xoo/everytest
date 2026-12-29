// A run: its timeline, a replay of its tests, and what changes while it goes on.
import { looksGood } from './looks';
import { expect, test } from './shop';

const headline = page => page.getByRole('heading', { level: 1 });

test('every test that failed has a replay', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  const failed = page.locator('.lane .bad');
  await expect(failed).toHaveCount(4);
  const seen: string[] = [];
  for (let at = 0; at < 4; at++) {
    await failed.nth(at).click();
    await expect(failed.nth(at)).toHaveAttribute('aria-pressed', 'true');
    await expect(failed.nth(at)).toBeFocused();
    seen.push((await page.locator('.part .heading h2').last().textContent())!);
    const time = page.getByRole('slider');
    await expect(time).toHaveAttribute('aria-valuetext', /step [45]: (Click “Place order”|“?The status)/i);
    await expect.poll(() => page.locator('.screen img').evaluate((image: HTMLImageElement) => image.naturalWidth)).toBeGreaterThan(0);
    // At its start the screen was another one.
    const end = await page.locator('.screen img').getAttribute('src');
    await page.locator('.steps button').first().click();
    await expect(time).toHaveAttribute('aria-valuetext', '0 ms, step 1: Open “/”');
    expect(await page.locator('.screen img').getAttribute('src')).not.toBe(end);
  }
  expect(new Set(seen).size).toBe(4);
});

test('says why, and points at what comes closest', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  await expect(headline(page)).toHaveText('Step 5 looks for the button “Place order”. The closest is “Pay now”.');
  await expect(page.locator('.screen b')).toHaveText('closest: button "Pay now"');
  const [box, screen] = [(await page.locator('.screen i').boundingBox())!, (await page.locator('.screen').boundingBox())!];
  expect((box.x - screen.x) / screen.width).toBeCloseTo(64 / 1440, 1);
  expect((box.y - screen.y) / screen.height).toBeCloseTo(560 / 1024, 1);
  await expect(page.getByRole('heading', { name: '2 more tests stop for the same reason' })).toBeVisible();
  await expect(page.getByRole('heading', { name: '1 test fails for another reason' })).toBeVisible();
  await expect(page.locator('.agent')).toContainText('everytest check checkout.spec.ts:14');
  await page.locator('.steps button').first().click();
  await expect(page.locator('.screen i')).toBeHidden();
});

test('plays, stops at the end, and listens to the keys', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  const clock = page.locator('.player output');
  await expect(clock).toHaveText('7.19 s');
  await page.keyboard.press('ArrowLeft');
  await expect(clock).toHaveText('2.04 s');
  await page.keyboard.press(' ');
  await expect(page.getByRole('button', { name: 'Pause the replay' })).toBeVisible();
  await expect(clock).toHaveText('7.19 s', { timeout: 15_000 });
  await expect(page.getByRole('button', { name: 'Play the replay' })).toBeVisible();
  await page.getByRole('slider').fill('0');
  await expect(clock).toHaveText('0 ms');
});

test('the address keeps the test that is open', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  await page.getByText('delivery.spec.ts:9').locator('..').getByRole('link').click();
  await expect(headline(page)).toHaveText('Step 4 expects “Delivery free”. It got “Delivery $4.00”.');
  await page.reload();
  await expect(headline(page)).toHaveText('Step 4 expects “Delivery free”. It got “Delivery $4.00”.');
});

test('a machine that waits says until when, and how to carry on', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  await expect(page.getByText(/The machine waits at step 5 until \d\d:\d\d\./)).toBeVisible();
  await page.getByRole('button', { name: 'Carry on from step 5' }).click();
  await expect(page.getByRole('dialog')).toContainText('everytest check checkout.spec.ts:14');
  await page.getByRole('button', { name: 'Close' }).click();
  await expect(page.getByRole('dialog')).toBeHidden();
});

test('a test of a terminal shows its text, and it is only text', async ({ pages, page }) => {
  await pages.open(`/runs/r_213?test=${encodeURIComponent('cli.spec.ts#11')}`);
  await expect(headline(page)).toHaveText('“shop › lists the mugs” passed');
  await expect(page.locator('.screen pre')).toContainText('<b>not bold</b>');
});

test('goes on by itself, also when the connection breaks', async ({ pages, page }) => {
  await pages.open('/runs/r_215');
  await expect(headline(page)).toContainText('8 of 12 pass.');
  await expect(headline(page)).toContainText('None failed so far.');
  await expect(page.locator('.lane .on')).toHaveCount(1);
  // The bar of a test that still runs grows, though nothing is said about it.
  const wide = () => page.locator('.lane .on').evaluate((bar: Element) => bar.getBoundingClientRect().width);
  await expect.poll(wide).toBeGreaterThan(40);
  await expect.poll(() => pages.live('look')).toBe(1);
  await pages.live('break');
  await expect.poll(() => pages.live('look')).toBe(1);
  await pages.live('end');
  await expect(headline(page)).toHaveText('All 12 tests pass');
  await expect(page.locator('.lane button')).toHaveCount(12);
});

test('goes on by itself when no answer lasts longer than what there is to tell', async ({ pages, page }) => {
  await pages.open('/runs/r_215');
  await expect(headline(page)).toContainText('8 of 12 pass.');
  await expect.poll(() => pages.live('look')).toBe(1);
  await pages.live('short');
  const again = () => page.waitForResponse(/r_215\/events\?from=[1-9]/);
  await again();
  await again();
  await expect(headline(page)).toContainText('8 of 12 pass.');
  await pages.live('end');
  await expect(headline(page)).toHaveText('All 12 tests pass');
  await expect(page.locator('.lane button')).toHaveCount(12);
});

test('a run in which no test ran does not look like one that passed', async ({ pages, page }) => {
  const isEmpty = { tests: 0, done: 0 };
  await page.route(/\/v1\/runs\/r_213(\/events.*)?$/, async route => {
    if (route.request().url().includes('/events')) return route.fulfill({ body: '' });
    await route.fulfill({ json: { ...(await (await route.fetch()).json()), ...isEmpty } });
  });
  await page.route(/accounts\/acme\/runs\?/, async route => {
    const { runs, more } = await (await route.fetch()).json();
    await route.fulfill({ json: { runs: runs.map(run => (run.id === 'r_213' ? { ...run, ...isEmpty } : run)), more } });
  });
  await pages.open('/acme/runs');
  const row = page.getByRole('link', { name: /213\s*no test ran/ });
  await expect(row.locator('.result svg')).toHaveCount(0);
  await row.click();
  await expect(headline(page)).toHaveText('No test ran in run 213');
  await expect(page.getByText('this says nothing about your app')).toBeVisible();
});

/** Leaves only the last screen of each test, or none. */
async function keep(page, many: number) {
  await page.route('**/runs/*/events*', async route => {
    const lines = (await (await route.fetch()).text()).split('\n');
    const last = new Map(lines.map((line, at) => [line.includes('"event":"screen"') ? JSON.parse(line).test : '', at]));
    await route.fulfill({ body: lines.filter((line, at) => !line.includes('"event":"screen"') || (many && last.get(JSON.parse(line).test) === at)).join('\n') });
  });
}

test('the last screen is not shown for the steps before it', async ({ pages, page }) => {
  await keep(page, 1);
  await pages.open('/runs/r_214');
  await expect(page.locator('.screen img')).toBeVisible();
  await expect(page.locator('.reel')).toHaveCount(0);
  const note = page.getByText('Only the last screen was kept.');
  await expect(note).toBeHidden();
  await page.getByRole('list', { name: 'Steps' }).getByRole('button').first().click();
  await expect(note).toBeVisible();
  await expect(page.locator('.screen img')).toBeHidden();
  await looksGood(page, 'last-screen');
  await page.keyboard.press('Space');
  await page.locator('.steps .bad button').click();
  await expect(note).toBeHidden();
  await expect(page.locator('.screen img')).toBeVisible();
});

test('a test that passed and has no screens offers no replay', async ({ pages, page }) => {
  await keep(page, 0);
  await pages.open('/runs/r_213');
  await page.locator('.lane button').first().click();
  await expect(page.getByText('No screens are kept of tests that pass.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play the replay' })).toHaveCount(0);
  await expect(page.getByText('Drag the line to replay it.')).toHaveCount(0);
});

test('a run whose tests are not known yet starts', async ({ pages, page }) => {
  const isNew = { tests: 0, done: 0 };
  await page.route(/\/v1\/runs\/r_215(\/events.*)?$/, async route => {
    if (route.request().url().includes('/events')) return route.fulfill({ body: '' });
    await route.fulfill({ json: { ...(await (await route.fetch()).json()), ...isNew } });
  });
  await page.route(/accounts\/acme\/runs\?/, async route => {
    const { runs, more } = await (await route.fetch()).json();
    await route.fulfill({ json: { runs: runs.map(run => (run.id === 'r_215' ? { ...run, ...isNew } : run)), more } });
  });
  await pages.open('/acme/runs');
  await page.getByRole('link', { name: /215\s*starts/ }).click();
  await expect(headline(page)).toHaveText('Run 215 starts');
});

test('a run that did not start says why, and how to go on', async ({ pages, page }) => {
  await pages.open('/runs/r_216');
  await expect(headline(page)).toHaveText('Run 216 did not start');
  await expect(page.getByText(/^Acme has used 200 of 200 minutes this month\. .* with --on\.$/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Copy: everytest check' })).toBeVisible();
});

test('a run that waits says for what, and then that it did not start', async ({ pages, page }) => {
  let state = 'waiting';
  const why = { waiting: 'acme has 2 going on already, which is as many as it may have at once', refused: 'there are no machines today' };
  await page.route('**/v1/runs/r_216', async route => {
    const answer = await route.fetch();
    await route.fulfill({ json: { ...(await answer.json()), state, why: why[state] } });
  });
  await pages.open('/runs/r_216');
  await expect(headline(page)).toHaveText('Run 216 waits for a machine');
  await expect(page.getByText('Acme has 2 going on already, which is as many as it may have at once.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Copy: everytest check' })).toHaveCount(0);
  state = 'refused';
  await expect(headline(page)).toHaveText('Run 216 did not start');
  await expect(page.getByText('There are no machines today.')).toBeVisible();
});
