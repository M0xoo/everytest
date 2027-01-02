// How each test went in the last runs, in the browser and on the real server.
import { looksGood, SCHEMES, SIZES } from './looks';
import { expect, makeProject, test, title } from './people';

/** How a test goes in a run: how long it takes, and what it says when it fails, for good or only at first. */
type Goes = { takes?: number; fails?: string; late?: string } | undefined;

const story = (tests: Record<string, Goes>) => {
  const all = Object.entries(tests).filter(([, goes]) => goes) as [string, NonNullable<Goes>][];
  const began = (test: string, attempt = 0) => ({ event: 'began', test, attempt, carries_on: false, at: 0, worker: 0 });
  const ended = (test: string, duration: number, error?: string) => ({ event: 'ended', test, status: error ? 'failed' : 'passed', duration, kept: false, errors: error ? [{ message: error }] : [], page_errors: [] });
  return [
    { event: 'run', version: 1, id: 'one', started: 1, root: '' },
    { event: 'found', tests: all.map(([id], at) => ({ id, project: '', file: 'shop.spec.ts', line: 3 + at, titles: ['shop', id], plugins: [] })) },
    ...all.flatMap(([id, { takes = 40, fails, late }]) => [began(id), ...(late ? [ended(id, takes, late), began(id, 1)] : []), ended(id, takes, fails)]),
    { event: 'finished', passed: all.every(([, { fails }]) => !fails), duration: 900 },
  ].map(line => `${JSON.stringify(line)}\n`).join('');
};

/** Sends finished runs, the oldest first. */
const send = (page, account: string, runs: { branch?: string; tests: Record<string, Goes> }[]) => page.evaluate(async ([account, runs]) => {
  const post = async (path: string, body: string, key?: string) => {
    const answer = await fetch(`/v1${path}`, { method: 'POST', headers: key ? { authorization: `Bearer ${key}` } : {}, body });
    if (!answer.ok) throw new Error(await answer.text());
    return answer.json();
  };
  const { key } = await post(`/accounts/${account}/keys`, JSON.stringify({ name: 'CI', project: 'shop-web' }));
  for (const [at, { branch, text }] of runs.entries()) {
    const run = await post('/runs', JSON.stringify({ id: `${branch}-${at}`, branch, person: 'Mara' }), key);
    await post(`/runs/${run.id}/events?from=0`, text, key);
  }
}, [account, runs.map(({ branch = 'main', tests }) => ({ branch, text: story(tests) }))] as const);

/** Twelve runs of main, and one of a branch in which everything is broken. */
const RUNS = [
  ...Array.from({ length: 12 }, (_, at) => ({
    tests: {
      'places an order': at > 8 ? { fails: 'Error: no button' } : {},
      'adds a mug': at % 4 === 1 ? { late: 'Error: too slow' } : {},
      'pays with a card': at === 5 ? { fails: 'Error: the card was refused' } : {},
      'prints the bill': { takes: at > 6 ? 2400 : 900 },
      'finds a mug': {},
    },
  })),
  { branch: 'cart', tests: { 'finds a mug': { fails: 'Error: no cart' } } },
];

const section = (page, name: string) => page.locator('section').filter({ has: page.getByRole('heading', { name }) });

test('first what fails or passes only now and then, then what is slow, over the last runs of main', async ({ visit }) => {
  const page = await visit('tests-rosa', '/tests-rosa/keys');
  await makeProject(page, 'shop-web');
  await send(page, 'tests-rosa', RUNS);
  await page.getByRole('link', { name: 'Tests', exact: true }).click();
  await expect(title(page)).toHaveText('Tests');
  await expect(page.getByText(/^The last 12 finished runs of main, since \d+ \w+: 5 tests\.$/)).toBeVisible();

  const bad = section(page, 'Fail, or pass only now and then').locator('li');
  await expect(bad).toHaveCount(3);
  await expect(bad.nth(0)).toContainText('places an order');
  await expect(bad.nth(0)).toContainText('No button');
  await expect(bad.nth(0)).toContainText('fails since run 10');
  await expect(bad.nth(1)).toContainText('second try in 3 of 12');
  await expect(bad.nth(2)).toContainText('failed in 1 of 12');
  const slow = section(page, 'Slow').locator('li');
  await expect(slow).toHaveCount(1);
  await expect(slow.first()).toContainText('prints the bill');
  await expect(slow.first()).toContainText('slower, was 900ms');
  await expect(slow.first()).toContainText('2.40s');

  // It leads to where it failed the last time, and not to the newest run.
  await bad.nth(2).getByRole('link').click();
  await expect(page).toHaveTitle('pays with a card · EveryTest');
  await expect(page.getByRole('link', { name: 'Run 6, back to the runs' })).toBeVisible();
});

test('another branch can be chosen, and a project without runs says so', async ({ visit, server }) => {
  const page = await visit('tests-omar', '/tests-omar/tests');
  await expect(page.getByRole('heading', { name: 'No runs yet' })).toBeVisible();
  await page.goto(`${server.address}/tests-omar/keys`);
  await makeProject(page, 'shop-web');
  await page.goto(`${server.address}/tests-omar/tests`);
  await expect(page.getByText('Once shop-web has runs')).toBeVisible();

  await send(page, 'tests-omar', RUNS.slice(-2));
  await page.reload();
  await expect(page.getByText(/^The last finished run of main/)).toBeVisible();
  await page.getByLabel('Branch').selectOption('cart');
  await expect(page.getByText(/^The last finished run of cart/)).toBeVisible();
  await expect(section(page, 'Fail, or pass only now and then').locator('li')).toContainText('finds a mug');
  await page.getByLabel('Branch').selectOption('All branches');
  await expect(page.getByText(/^The last 2 finished runs of all branches/)).toBeVisible();
  await expect(page.getByLabel('Branch')).toHaveValue('');
});

test('a test that is gone says so, and runs without a failure too', async ({ visit, server }) => {
  const page = await visit('tests-lena', '/tests-lena/keys');
  await makeProject(page, 'shop-web');
  await send(page, 'tests-lena', [{ tests: { 'adds a mug': {} } }]);
  await page.goto(`${server.address}/tests-lena/tests`);
  await expect(page.getByText('No test failed in this run.')).toBeVisible();
  await expect(page.getByText('No test takes a second or longer.')).toBeVisible();
  await send(page, 'tests-lena', [{ tests: { 'sends a gift': { fails: 'Error: no gift' } } }, { tests: { 'adds a mug': {} } }].map(run => ({ ...run, branch: 'next' })));
  await page.goto(`${server.address}/tests-lena/tests?branch=next`);
  await expect(section(page, 'Fail, or pass only now and then').locator('li')).toContainText('not in the last run');
});

test('the page fits every screen', async ({ visit, server }) => {
  const page = await visit('tests-dora', '/tests-dora/keys');
  await makeProject(page, 'shop-web');
  // As many as the page looks at.
  await send(page, 'tests-dora', [...RUNS, ...RUNS, ...RUNS, ...RUNS].filter(run => !('branch' in run)));
  await page.goto(`${server.address}/tests-dora/tests`);
  await expect(section(page, 'Slow').locator('li')).toHaveCount(1);
  for (const [width, height] of SIZES) {
    for (const colorScheme of SCHEMES) {
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme });
      await looksGood(page, 'tests');
    }
  }
});
