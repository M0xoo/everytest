// A run: it opens on the first failure, shows a test again step by step, and what changes while it goes on.
import { looksGood, SIZES } from './looks';
import { expect, test } from './shop';

const headline = page => page.getByRole('heading', { level: 1 });
const tests = page => page.getByRole('navigation', { name: 'Tests' });
const failed = page => tests(page).locator('a.bad');
const steps = page => page.getByRole('list', { name: 'Steps' });
const image = page => page.locator('.shot img');
const middle = (page, name: string) => page.locator('.middle, .lengths').getByRole('heading', { name, exact: true });

test('every test that failed has a replay', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  await expect(failed(page)).toHaveCount(4);
  for (const name of ['places an order', 'pays with a saved card', 'keeps a note for the driver', 'has free delivery from $50']) {
    await tests(page).getByRole('link', { name }).click();
    await expect(headline(page)).toHaveText(name);
    await expect(tests(page).getByRole('link', { name })).toBeFocused();
    await expect(steps(page).locator('.bad [aria-current]')).toBeVisible();
    await expect.poll(() => image(page).evaluate((image: HTMLImageElement) => image.naturalWidth)).toBeGreaterThan(0);
  }
});

test('opens on the first failure: why, and what comes closest', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  await expect(headline(page)).toHaveText('places an order');
  await expect(steps(page).locator('.bad')).toContainText('No button is called “Place order”. The closest is the button “Pay now”. checkout.spec.ts:19');
  const [box, screen] = [(await page.locator('.shot i').boundingBox())!, (await page.locator('.shot').boundingBox())!];
  expect((box.x - screen.x) / screen.width).toBeCloseTo(64 / 1440, 1);
  expect((box.y - screen.y) / screen.height).toBeCloseTo(560 / 1024, 1);
  await steps(page).getByRole('button').first().click();
  await expect(page.locator('.shot i')).toBeHidden();
  // One line of time, and those that passed are folded.
  await expect(page.locator('.track, .lane')).toHaveCount(1);
  await expect(tests(page).getByRole('link', { name: 'adds a mug' })).toBeHidden();
  await tests(page).getByText('9 passed').click();
  await expect(tests(page).getByRole('link', { name: 'adds a mug' })).toBeVisible();
});

test('a step shows the screen after it', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  for (const [step, screen] of [['Open “/”', 'home'], ['Click “Enamel mug, green”', 'cart'], ['Click “Check out”', 'checkout']]) {
    await steps(page).getByRole('button', { name: step }).click();
    await expect(image(page)).toHaveAttribute('src', new RegExp(`${screen}\\.svg$`));
    await expect(steps(page).getByRole('button', { name: step })).toHaveAttribute('aria-current', 'step');
  }
  await page.keyboard.press('ArrowLeft');
  await expect(image(page)).toHaveAttribute('src', /cart\.svg$/);
});

test('says which commit it tested, for whom, and where that is', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  const about = page.locator('.sum');
  await expect(about).toContainText(/Say what the button does.*checkout-words.*a41c9e2.*Mara.*22\.0s.*9 min ago/);
  await expect(about.getByRole('link', { name: 'a41c9e2' })).toHaveAttribute('href', 'https://github.com/tinmug/shop/commit/a41c9e2');
  await expect(about.getByRole('link', { name: 'Pull request 12' })).toHaveAttribute('href', 'https://github.com/tinmug/shop/pull/12');
});

test('tests with the same cause are together, and can be searched', async ({ pages, page }) => {
  await page.route('**/runs/r_214/events*', async route => {
    // The same failure in many tests.
    const lines = (await (await route.fetch()).text()).trim().split('\n').map(line => JSON.parse(line));
    const of = lines.filter(line => line.test === 'checkout.spec.ts#0');
    const found = lines.find(line => line.event === 'found');
    const more = Array.from({ length: 297 }, (_, at) => `many#${at}`);
    found.tests.push(...more.map((id, at) => ({ ...found.tests[0], id, titles: ['shop', `orders mug ${at}`] })));
    const all = [...lines.slice(0, -1), ...more.flatMap(id => of.map(line => ({ ...line, test: id }))), lines.at(-1)];
    await route.fulfill({ body: all.map(line => `${JSON.stringify(line)}\n`).join('') });
  });
  await pages.open('/runs/r_214');
  await expect(headline(page)).toHaveText('places an order');
  const cause = tests(page).locator('.cause');
  await expect(cause).toHaveCount(1);
  await expect(cause.locator('summary')).toHaveText(/No button is called “Place order”.*300 tests/);
  await expect(failed(page).filter({ hasText: 'orders mug' }).first()).toBeHidden();
  await expect(tests(page).getByRole('link', { name: 'has free delivery' })).toBeVisible();
  await page.getByLabel('Find a test').fill('mug 296');
  await expect(tests(page).locator('a:visible')).toHaveText(['orders mug 296']);
  await page.getByLabel('Find a test').fill('');
  await expect(failed(page).filter({ hasText: 'orders mug' }).first()).toBeHidden();
  await looksGood(page, 'many');
});

test('on a tablet the screen can be read, with the line of time and the steps below it', async ({ pages, page }) => {
  await page.setViewportSize({ width: 768, height: 1024 });
  await pages.open('/runs/r_214');
  const box = async (of: string) => (await page.locator(of).boundingBox())!;
  await expect(image(page)).toBeVisible();
  await expect.poll(async () => (await box('.shot img')).width).toBeGreaterThan(440);
  const [screen, time, list] = [await box('.shot'), await box('.time'), await box('.steps')];
  expect(screen.y + screen.height).toBeLessThan(time.y);
  expect(time.y + time.height).toBeLessThanOrEqual(list.y);
  await expect(steps(page).locator('.bad')).toBeInViewport();
});

test('on a phone the reason is above the screen, and the failures are turned one by one', async ({ pages, page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await pages.open('/runs/r_214');
  // What failed is the first thing there, and what is chosen comes into view.
  await expect(failed(page)).toHaveCount(4);
  for (const test of await failed(page).all()) await expect(test).toBeInViewport();
  const why = page.locator('.above').getByText('No button is called “Place order”.').last();
  await expect(why).toBeInViewport();
  await expect(image(page)).toBeVisible();
  expect((await why.boundingBox())!.y).toBeLessThan((await image(page).boundingBox())!.y);
  await expect(page.getByRole('button', { name: 'Copy for agent' })).toBeInViewport();
  await expect(page.getByText('1 of 4 failed')).toBeVisible();
  await expect(page.getByRole('button', { name: 'The test before' })).toBeDisabled();
  await page.getByRole('button', { name: 'The next test' }).click();
  await expect(headline(page)).toHaveText('pays with a saved card');
  await expect(page.getByRole('button', { name: 'The next test' })).toBeFocused();
  // The rest of the account is behind one line.
  await page.getByRole('link', { name: /back to the runs/ }).click();
  await expect(page.locator('.switch summary')).toHaveText('Tinmug / All runs');
  await expect(page.getByRole('link', { name: 'Team' })).toBeHidden();
  await page.locator('.switch summary').click();
  for (const name of [/^shop-web 4 failed/, 'Projects and keys', 'Machines', 'Team']) await expect(page.getByRole('link', { name, exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Sign out' })).toBeVisible();
});

test('an agent gets all it needs', async ({ pages, page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: async (text: string) => { (window as any).copied = text; } } });
  });
  await pages.open('/runs/r_214');
  await page.getByRole('button', { name: 'Copy for agent' }).click();
  await expect(page.getByText('Copied. Paste it to your agent.')).toBeVisible();
  const copied = await page.evaluate(() => (window as any).copied);
  expect(copied).toContain('The test "shop › places an order" in checkout.spec.ts:14 fails.');
  expect(copied).toContain("✗ page.getByRole('button', { name: 'Place order' }).click()");
  expect(copied).toContain('The closest: button "Pay now"');
  expect(copied).toContain('everytest check checkout.spec.ts:14');
});

test('the test that is open is marked in the list, also when it is folded', async ({ pages, page }) => {
  await pages.open(`/runs/r_214?test=${encodeURIComponent('cli.spec.ts#11')}`);
  await expect(tests(page).getByRole('link', { name: 'lists the mugs' })).toBeInViewport();
  await expect(tests(page).getByRole('link', { name: 'lists the mugs' })).toHaveAttribute('aria-current', 'true');
  await tests(page).getByText('9 passed').click();
  await expect(tests(page).getByRole('link', { name: 'lists the mugs' })).toBeHidden();
});

test('on a phone a link to a test shows that test', async ({ pages, page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await pages.open(`/runs/r_214?test=${encodeURIComponent('cli.spec.ts#11')}`);
  await expect(headline(page)).toHaveText('lists the mugs');
  await expect(headline(page)).toBeInViewport();
});

test('on a phone every test of a run that passed can be seen', async ({ pages, page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await pages.open('/runs/r_213');
  await expect(page.locator('.lengths li')).toHaveCount(14);
  await page.locator('.lengths li').last().scrollIntoViewIfNeeded();
  await expect(page.locator('.lengths li').last()).toBeInViewport();
});

test('a run that goes on can be stopped, by those who may', async ({ pages, page }) => {
  const stop = page.getByRole('button', { name: 'Stop', exact: true });
  await pages.open('/runs/r_214');
  await expect(headline(page)).toHaveText('places an order');
  await expect(stop).toHaveCount(0);
  await page.goto(`${pages.address}/runs/r_215`);
  await stop.click();
  await page.getByRole('dialog').getByRole('button', { name: 'No' }).click();
  await expect(page.locator('.sum')).toContainText('10 of 14 done');
  await stop.click();
  await page.getByRole('dialog').getByRole('button', { name: 'Stop' }).click();
  await expect(page.locator('.sum')).toContainText('Stopped: somebody stopped it');
  await expect(stop).toHaveCount(0);

  await page.route('**/v1/me', async route => {
    const me = await (await route.fetch()).json();
    await route.fulfill({ json: { ...me, accounts: me.accounts.map(account => ({ ...account, role: 'viewer' })) } });
  });
  await page.route(/\/v1\/runs\/r_215$/, async route => route.fulfill({ json: { ...(await (await route.fetch()).json()), state: 'running' } }));
  await page.reload();
  await expect(page.locator('.sum')).toContainText('10 of 14 done');
  await expect(stop).toHaveCount(0);
});

test('no test of a run that was stopped still runs', async ({ pages, page }) => {
  await pages.open('/runs/r_149');
  const last = page.getByRole('link', { name: 'switches to French' });
  await expect(last).toBeVisible();
  await expect(last.locator('.dot')).toHaveCount(0);
});

test('plays, stops at the end, and listens to the keys', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  const clock = page.locator('.player output');
  await expect(clock).toHaveText('7.19s');
  await page.getByRole('slider').fill('0');
  await expect(clock).toHaveText('0ms');
  await page.keyboard.press(' ');
  await expect(page.getByRole('button', { name: 'Pause the replay' })).toBeVisible();
  await expect(clock).toHaveText('7.19s', { timeout: 15_000 });
  await expect(page.getByRole('button', { name: 'Play the replay' })).toBeVisible();
});

test('the requests are beside the steps', async ({ pages, page }) => {
  await pages.open(`/runs/r_214?test=${encodeURIComponent('delivery.spec.ts#3')}`);
  await expect(steps(page).locator('.bad')).toContainText('Expected “Delivery free”, got “Delivery $4.00”.');
  await page.getByRole('button', { name: 'Network 2, 1 failed' }).click();
  await expect(steps(page)).toBeHidden();
  await expect(page.locator('.requests .bad')).toContainText(/404\s*\/words\.txt\?of=the-checkout/);
  // It stays open for the next test.
  await tests(page).getByRole('link', { name: 'places an order' }).click();
  await expect(page.locator('.requests li')).toHaveCount(2);
  // Nothing is offered that has nothing in it.
  await expect(page.locator('.tabs button')).toHaveText(['Steps', /Network/]);
});

test('the address keeps the test that is open', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  await tests(page).getByRole('link', { name: 'has free delivery' }).click();
  await expect(headline(page)).toHaveText('has free delivery from $50');
  await page.reload();
  await expect(headline(page)).toHaveText('has free delivery from $50');
});

test('a machine that waits says until when, and how to carry on', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  await expect(page.getByText(/The machine waits until \d\d:\d\d/)).toBeVisible();
  await page.getByRole('button', { name: 'Carry on from step 5' }).click();
  await expect(page.getByRole('dialog')).toContainText('everytest check checkout.spec.ts:14');
  await page.getByRole('button', { name: 'Close' }).click();
  await expect(page.getByRole('dialog')).toBeHidden();
});

test('a test of a terminal shows its text, and it is only text', async ({ pages, page }) => {
  await pages.open(`/runs/r_213?test=${encodeURIComponent('cli.spec.ts#11')}`);
  await expect(headline(page)).toHaveText('lists the mugs');
  await expect(page.locator('.screen pre')).toContainText('<b>not bold</b>');
});

test('tests that were skipped or have no steps say so', async ({ pages, page }) => {
  await pages.open(`/runs/r_214?test=${encodeURIComponent('language.spec.ts#10')}`);
  await expect(middle(page, 'Skipped')).toBeVisible();
  await tests(page).getByText('9 passed').click();
  await tests(page).getByRole('link', { name: 'rounds a price' }).click();
  await expect(middle(page, 'Passed')).toBeVisible();
  await expect(page.getByText(/This test has no steps\./)).toBeVisible();
  await expect(page.locator('.tabs')).toHaveCount(0);
  await expect(page.getByRole('slider')).toHaveCount(0);
});

test('a run in which all pass says so, and lists its tests', async ({ pages, page }) => {
  await pages.open('/runs/r_213');
  await expect(middle(page, 'All 14 tests passed')).toBeVisible();
  await expect(tests(page).getByRole('link')).toHaveCount(14);
  await expect(page.locator('.lengths li')).toHaveCount(14);
  const took = await page.locator('.lengths i').evaluateAll((bars: HTMLElement[]) => bars.map(bar => Number(bar.style.getPropertyValue('--share'))));
  expect(took).toEqual([...took].sort((a, b) => b - a));
  await tests(page).getByRole('link', { name: 'adds a mug' }).click();
  await expect(headline(page)).toHaveText('adds a mug');
});

test('shows when each test ran, and which it is, for each worker', async ({ pages, page }) => {
  await pages.open('/runs/r_214');
  await page.getByRole('link', { name: 'Tests over time' }).click();
  await expect(page.locator('.lane')).toHaveCount(2);
  await expect(page.locator('.lane a')).toHaveCount(14);
  await expect(page.locator('.lane .bad')).toHaveCount(4);
  for (const name of ['places an order', 'rounds a price']) await expect(page.locator('.lane').getByText(name, { exact: true })).toBeVisible();
  await expect(page.getByRole('slider')).toHaveCount(0);
  await page.reload();
  await page.locator('.lane').getByRole('link', { name: 'shop › removes a mug, passed' }).click();
  await expect(headline(page)).toHaveText('removes a mug');
});

test('goes on by itself, also when the connection breaks', async ({ pages, page }) => {
  await pages.open('/runs/r_215');
  await expect(page.locator('.sum')).toContainText('10 of 14 done');
  await expect(page.locator('.so-far')).toHaveText(/^\d+m \d+s so far$/);
  await expect(tests(page).getByText('3 waiting')).toBeVisible();
  // The test that runs now is open, as far as it is.
  await expect(headline(page)).toHaveText('switches to French');
  await expect(steps(page).locator('.dot')).toHaveCount(1);
  await expect(image(page)).toHaveAttribute('src', /home\.svg$/);
  await page.getByRole('link', { name: 'Tests over time' }).click();
  // The bar of a test that still runs grows, though nothing is said about it.
  const wide = () => page.locator('.lane .on').evaluate((bar: Element) => bar.getBoundingClientRect().width);
  await expect(page.locator('.lane .on')).toHaveCount(1);
  const first = await wide();
  await expect.poll(wide).toBeGreaterThan(first);
  await page.goto(`${pages.address}/runs/r_215`);
  await expect.poll(() => pages.live('look')).toBe(1);
  await pages.live('break');
  await expect.poll(() => pages.live('look')).toBe(1);
  await pages.live('end');
  await expect(middle(page, 'All 14 tests passed')).toBeVisible();
  await expect(tests(page).getByRole('link')).toHaveCount(14);
});

test('says when the connection is lost, and goes on when it is back', async ({ pages, page }) => {
  await pages.open('/runs/r_215');
  await expect.poll(() => pages.live('look')).toBe(1);
  const lost = page.getByRole('status').filter({ hasText: 'No connection to the server. Trying again.' });
  const soFar = page.locator('.so-far');
  await expect(soFar).toHaveText(/so far$/);
  await page.route('**/runs/r_215/events*', route => route.abort());
  await expect(lost).toHaveCount(0);
  await pages.live('break');
  await expect(lost).toBeVisible();
  // Nothing on the page goes on as if somebody still told it.
  const then = await soFar.textContent();
  await page.waitForTimeout(1500);
  await expect(soFar).toHaveText(then);
  for (const [width, height] of SIZES) {
    await page.setViewportSize({ width, height });
    await looksGood(page, 'lost');
  }
  await page.unroute('**/runs/r_215/events*');
  await expect(lost).toHaveCount(0);
  await expect(soFar).not.toHaveText(then);
  await pages.live('end');
  await expect(middle(page, 'All 14 tests passed')).toBeVisible();
});

test('asks again when an answer is no longer than what there is to tell', async ({ pages, page }) => {
  await pages.open('/runs/r_215');
  await expect(page.locator('.sum')).toContainText('10 of 14 done');
  await expect.poll(() => pages.live('look')).toBe(1);
  await pages.live('short');
  const again = () => page.waitForResponse(/r_215\/events\?from=[1-9]/);
  await again();
  await again();
  await expect(page.locator('.sum')).toContainText('10 of 14 done');
  await pages.live('end');
  await expect(middle(page, 'All 14 tests passed')).toBeVisible();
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
  await expect(image(page)).toBeVisible();
  const note = page.getByText('Only the last screen was kept.');
  await expect(note).toBeHidden();
  await steps(page).getByRole('button').first().click();
  await expect(note).toBeVisible();
  await expect(image(page)).toBeHidden();
  await looksGood(page, 'last-screen');
  await steps(page).locator('.bad button').first().click();
  await expect(note).toBeHidden();
  await expect(image(page)).toBeVisible();
});

test('a test that passed and has no screens offers no replay', async ({ pages, page }) => {
  await keep(page, 0);
  await pages.open(`/runs/r_213?test=${encodeURIComponent('cart.spec.ts#4')}`);
  await expect(page.getByText('No screens are kept of tests that pass.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play the replay' })).toHaveCount(0);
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
  const row = page.getByRole('link', { name: /#215/ });
  await expect(row).toContainText('starts');
  await row.click();
  await expect(middle(page, 'Starts')).toBeVisible();
});

test('a run that did not start says why, and how to go on', async ({ pages, page }) => {
  await pages.open('/runs/r_216');
  await expect(middle(page, 'Not started')).toBeVisible();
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
  await expect(middle(page, 'Waits for a machine')).toBeVisible();
  await expect(page.getByText('Acme has 2 going on already, which is as many as it may have at once.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Copy: everytest check' })).toHaveCount(0);
  await expect(page.getByText('It starts by itself when there is room.')).toBeVisible();
  await expect(page.locator('.ahead').getByRole('link', { name: 'Run 215' })).toHaveAttribute('href', '/runs/r_215');
  state = 'refused';
  await expect(middle(page, 'Not started')).toBeVisible();
  await expect(page.getByText('There are no machines today.')).toBeVisible();
});

test('a run that nothing was heard of says what can be done', async ({ pages, page }) => {
  await page.route('**/v1/runs/r_149', async route => {
    const answer = await route.fetch();
    await route.fulfill({ json: { ...(await answer.json()), tests: 0, done: 0, why: 'nothing was heard of it for a minute' } });
  });
  await page.route('**/v1/runs/r_149/events*', route => route.fulfill({ body: '' }));
  await pages.open('/runs/r_149');
  await expect(middle(page, 'Stopped')).toBeVisible();
  await expect(page.getByText('Nothing was heard of it for a minute.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Copy: everytest check' })).toBeVisible();
});

test('a picture that is gone says so', async ({ pages, page }) => {
  await page.route('**/v1/runs/r_214/pictures/*', route => route.fulfill({ status: 404, body: '' }));
  await pages.open('/runs/r_214');
  await expect(page.getByText('The server does not have this picture.')).toBeVisible();
  await expect(page.locator('.shot')).toBeHidden();
});
