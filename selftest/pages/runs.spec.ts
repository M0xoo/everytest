// The runs of an account: what a row says, finding one, and what changes while somebody looks.
import { expect, test } from './shop';

const title = page => page.getByRole('heading', { level: 1 });
const rows = page => page.locator('.runs li:visible');

test('a row says how a run went, on which commit, and when', async ({ pages, page }) => {
  await pages.open('/acme');
  await expect(title(page)).toHaveText('All runs');
  await expect(rows(page)).toHaveCount(4);
  await expect(rows(page).nth(0)).toContainText('Not started: monthly limit reached');
  await expect(rows(page).nth(1)).toContainText(/Say what the button does\s+shop-web\s+#215 · a41c9e2.*10 of 14.*fix-agent/);
  await expect(rows(page).nth(2)).toContainText(/checkout-words.*4 failed.*9 passed.*1 skipped.*Mara.*22\.0s.*9 min ago/);
  await expect(rows(page).nth(2).getByRole('img', { name: 'Failed' })).toBeVisible();
  // Each heading stands above what it names.
  const lefts = (row: string) => page.locator(row).first().locator(':scope > *').evaluateAll(cells => cells.slice(1, 5).map(cell => Math.round(cell.getBoundingClientRect().left)));
  expect(await lefts('.run.columns')).toEqual(await lefts('a.run'));
  // Nobody said what this one is about.
  await expect(rows(page).nth(3)).toContainText('Run 213');
  await page.getByRole('button', { name: 'Earlier runs' }).click();
  await expect(rows(page)).toHaveCount(7);
  await expect(rows(page).nth(6)).toContainText('Stopped');
  await expect(page.getByRole('button', { name: 'Earlier runs' })).toBeHidden();
  await rows(page).nth(2).getByRole('link').click();
  await expect(title(page)).toHaveText('places an order');
});

test('a run in which no test ran does not look like one that passed', async ({ pages, page }) => {
  await pages.open('/acme');
  await page.getByRole('button', { name: 'Earlier runs' }).click();
  const row = page.getByRole('link', { name: /#212/ });
  await expect(row.getByRole('img', { name: 'No test ran' })).toBeVisible();
  await expect(row).toContainText('No test ran');
  await row.click();
  await expect(page.getByRole('heading', { name: 'No test ran' })).toBeVisible();
  await expect(page.getByText('Look at which files and names the command was given.')).toBeVisible();
});

test('finds runs by their words, and those that failed', async ({ pages, page }) => {
  await pages.open('/acme');
  await expect(rows(page)).toHaveCount(4);
  // Also what did not start, was stopped or tested nothing.
  await page.getByRole('button', { name: 'Failed' }).click();
  await expect(rows(page)).toHaveCount(2);
  await page.getByLabel('Branch').selectOption('main');
  await expect(rows(page)).toHaveCount(0);
  await expect(page.getByText('None of the last 4 runs is like this.')).toBeVisible();
  await page.getByRole('button', { name: 'All', exact: true }).click();
  await expect(rows(page)).toHaveCount(1);
  await expect(page.getByLabel('Branch')).toHaveValue('main');
  await page.getByLabel('Branch').selectOption('checkout-words');
  await expect(rows(page)).toHaveCount(3);
  await page.getByRole('searchbox').fill('A41C fix-agent');
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page)).toContainText('#215');
});

test('the list is as somebody left it, after a run and after a reload', async ({ pages, page }) => {
  await pages.open('/acme?project=shop-web');
  await page.getByRole('button', { name: 'Failed' }).click();
  await page.getByLabel('Branch').selectOption('checkout-words');
  await page.getByRole('searchbox').fill('mara');
  const isAsLeft = async () => {
    await expect(rows(page)).toHaveCount(1);
    await expect(rows(page)).toContainText('#214');
    await expect(title(page)).toHaveText('shop-web');
    await expect(page.getByRole('button', { name: 'Failed' })).toHaveAttribute('aria-pressed', 'true');
    await expect(page.getByLabel('Branch')).toHaveValue('checkout-words');
    await expect(page.getByRole('searchbox')).toHaveValue('mara');
  };
  await isAsLeft();
  await page.reload();
  await isAsLeft();
  await rows(page).getByRole('link').click();
  await expect(title(page)).toHaveText('places an order');
  await page.getByRole('link', { name: 'Run 214, back to the runs' }).click();
  await isAsLeft();
});

test('how many tests fail in a project changes with the list', async ({ pages, page }) => {
  await pages.open('/acme');
  const project = page.getByRole('navigation', { name: 'Projects' }).getByRole('link', { name: 'tinmug-cli' });
  await expect(project).toHaveText('tinmug-cli');
  await page.route(/accounts\/acme\/fixes/, async route => {
    const said = await (await route.fetch()).json();
    await route.fulfill({ json: { ...said, projects: said.projects.map(one => ({ ...one, failing: one.id === 'tinmug-cli' ? 3 : 0 })) } });
  });
  await page.route(/accounts\/acme\/runs\?/, async route => {
    const { runs, more } = await (await route.fetch()).json();
    await route.fulfill({ json: { runs: [{ ...runs[2], id: 'r_217', number: 217, project: 'tinmug-cli', started: Date.now(), failed: 3 }, ...runs], more } });
  });
  await expect(project).toContainText('3 failed', { timeout: 15_000 });
  await expect(page.getByRole('navigation', { name: 'Projects' }).getByRole('link', { name: 'shop-web' })).toHaveText('shop-web');
});

test('each project has its runs, and says how many tests fail', async ({ pages, page }) => {
  await pages.open('/acme');
  const projects = page.getByRole('navigation', { name: 'Projects' });
  await expect(projects.getByRole('link', { name: 'shop-web' })).toContainText('4 failed');
  await expect(projects.getByTitle('4 tests fail in the newest runs of its branches')).toBeVisible();
  await projects.getByRole('link', { name: 'shop-web' }).click();
  await expect(title(page)).toHaveText('shop-web');
  await expect(rows(page).nth(2)).toContainText(/Say what the button does\s+#214/);
  await projects.getByRole('link', { name: 'tinmug-cli' }).click();
  await expect(title(page)).toHaveText('tinmug-cli');
  await expect(page.getByRole('heading', { name: 'No runs yet' })).toBeVisible();
  await expect(page.getByRole('combobox').locator('option')).toHaveText(['tinmug-cli']);
});

test('many projects can be searched', async ({ pages, page }) => {
  const names = ['shop-web', 'shop-api', 'mail', 'stock', 'labels', 'office', 'kiosk', 'tills'];
  await page.route('**/v1/accounts/acme/projects', route => route.fulfill({ json: names.map(id => ({ id })) }));
  await pages.open('/acme');
  await page.getByLabel('Find a project').fill('shop');
  await expect(page.getByRole('navigation', { name: 'Projects' }).getByRole('link', { name: /^(?!All)/ })).toHaveText([/shop-web/, 'shop-api']);
});

test('what a commit says is only text', async ({ pages, page }) => {
  await page.route(/accounts\/acme\/runs\?/, async route => {
    const { runs, more } = await (await route.fetch()).json();
    await route.fulfill({ json: { runs: runs.map(run => ({ ...run, message: '<img src=x onerror=alert(1)>' })), more } });
  });
  await pages.open('/acme');
  await expect(rows(page).nth(2)).toContainText('<img src=x onerror=alert(1)>');
  await expect(page.locator('.runs img')).toHaveCount(0);
});

test('the list goes on by itself, and keeps what somebody holds', async ({ pages, page }) => {
  await pages.open('/acme');
  await expect(rows(page)).toHaveCount(4);
  await page.getByRole('link', { name: /#214/ }).focus();
  await page.route(/accounts\/acme\/runs\?/, async route => {
    const { runs, more } = await (await route.fetch()).json();
    const next = { ...runs[1], id: 'r_217', number: 217, started: Date.now(), state: 'waiting', tests: 0, done: 0 };
    await route.fulfill({ json: { runs: [next, ...runs.map(run => (run.id === 'r_215' ? { ...run, done: 12 } : run))], more } });
  });
  await expect(rows(page)).toHaveCount(5, { timeout: 15_000 });
  await expect(rows(page).nth(0)).toContainText('Waits for a machine');
  await expect(rows(page).nth(0)).not.toContainText('no tests');
  await expect(rows(page).nth(2)).toContainText('12 of 14');
  await expect(page.getByRole('link', { name: /#214/ })).toBeFocused();
});

test('says the minutes of each account, and opens the last one again', async ({ pages, page }) => {
  await pages.open('/');
  await page.locator('.switch summary').click();
  await expect(page.locator('.switch').getByRole('link', { name: 'Mara' })).toContainText('only you, 5 of 200 minutes');
  await expect(page.locator('.switch').getByRole('link', { name: 'Only looking' })).toContainText('2 people');
  await page.locator('.switch').getByRole('link', { name: 'Tinmug' }).click();
  await expect(title(page)).toHaveText('All runs');
  await page.goto(`${pages.address}/`);
  await expect(page.locator('.switch summary')).toContainText('Tinmug');
  await page.getByRole('link', { name: 'Machines' }).click();
  await expect(page.locator('.facts')).toContainText('138 of 200 minutes');
  await expect(page.getByText('10 minutes, 2 processors, 4 GB')).toBeVisible();
});

test('says that a page is not there', async ({ pages, page }) => {
  for (const path of ['/nobody', '/acme/nothing', '/runs/r_1']) {
    await pages.open(path);
    await expect(title(page)).toHaveText('There is no such page');
  }
});
