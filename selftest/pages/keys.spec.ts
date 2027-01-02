// Projects and keys in the browser, on the real server: what is shown once, what stops, and who may do what.
import { looksGood } from './looks';
import { expect, makeKey, makeProject, makeTeam, test, title } from './people';

/** What the server says to whoever has the key. */
const status = async (request, address: string, key: string) => (await request.get(`${address}/v1/key`, { headers: { authorization: `Bearer ${key}` } })).status();

test('a key is shown once, says when it was used, and stops when it is withdrawn', async ({ visit, server, request }) => {
  const page = await visit('keys-rosa', '/keys-rosa/keys');
  await expect(title(page)).toHaveText('0 projects, 0 keys');
  await expect(page.getByText('Make a project first.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Make the key' })).toBeHidden();
  await makeProject(page, 'shop-web');

  const key = await makeKey(page, 'nightly');
  expect(key).toMatch(/^everytest_key_/);
  await expect(title(page)).toHaveText('1 project, 1 key');
  await expect(page.locator('.table li').filter({ hasText: 'nightly' })).toBeVisible();
  await expect(page.getByText('shop-web, by keys-rosa')).toBeVisible();
  expect(await status(request, server.address, key)).toBe(200);

  await page.reload();
  await expect(page.getByText(/^used (today|yesterday), \d\d:\d\d$/)).toBeVisible();
  expect(await page.content()).not.toContain('everytest_key_');

  await page.getByRole('button', { name: 'Withdraw nightly' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'No' }).click();
  expect(await status(request, server.address, key)).toBe(200);
  await page.getByRole('button', { name: 'Withdraw nightly' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Withdraw' }).click();
  await expect(title(page)).toHaveText('1 project, 0 keys');
  await expect(title(page)).toBeFocused();
  expect(await status(request, server.address, key)).toBe(401);
});

test('a key with a limit says how much of it is used', async ({ visit }) => {
  const page = await visit('keys-omar', '/keys-omar/keys');
  await makeProject(page, 'shop-web');
  await page.evaluate(async () => {
    const key = { name: 'fix-agent', project: 'shop-web', minutes: 50 };
    await fetch('/v1/accounts/keys-omar/keys', { method: 'POST', body: JSON.stringify(key) });
  });
  await page.reload();
  await expect(page.getByText('shop-web, by keys-omar, 0 of 50 minutes')).toBeVisible();
});

test('a key that only reads says so, and cannot send a run', async ({ visit, server, request }) => {
  const page = await visit('keys-nora', '/keys-nora/keys');
  await makeProject(page, 'shop-web');
  await page.getByLabel('It may').selectOption('only read runs');
  const key = await makeKey(page, 'board');
  await expect(page.getByText('shop-web, only reads, by keys-nora')).toBeVisible();
  expect(await status(request, server.address, key)).toBe(200);
  const sent = await request.post(`${server.address}/v1/runs`, { headers: { authorization: `Bearer ${key}` }, data: { id: 'one', person: 'Nora' } });
  expect(sent.status()).toBe(403);
  // So the way to a first run does not ask for this key.
  await page.goto(`${server.address}/keys-nora`);
  await expect(page.getByRole('button', { name: 'Make its key' })).toBeVisible();
});

test('a key works until the end of the day that is chosen', async ({ visit }) => {
  const page = await visit('keys-lena', '/keys-lena/keys');
  await makeProject(page, 'shop-web');
  await page.getByLabel('Last day').fill('2099-03-17');
  await makeKey(page, 'long');
  await expect(page.getByText('ends 17 March 2099')).toBeVisible();
  const ends = await page.evaluate(async () => (await (await fetch('/v1/accounts/keys-lena/keys')).json())[0].ends);
  expect(ends).toBe(await page.evaluate(() => new Date('2099-03-17T23:59:59').getTime()));
});

test('a project that is deleted takes its keys with it, and says which', async ({ visit, server, request }) => {
  const page = await visit('keys-olga', '/keys-olga/keys');
  await makeProject(page, 'shop-web');
  await page.getByLabel('New project').fill('shop-web');
  await page.getByRole('button', { name: 'Make the project' }).click();
  await expect(page.getByRole('alert').first()).toHaveText('keys-olga has a project shop-web already');
  const key = await makeKey(page, 'nightly');
  await page.getByRole('button', { name: 'Delete shop-web' }).click();
  await expect(page.getByRole('dialog')).toContainText('This key stops working:nightly, for shop-web');
  await page.getByRole('dialog').getByRole('button', { name: 'Delete' }).click();
  await expect(title(page)).toHaveText('0 projects, 0 keys');
  await expect(page.locator('.made')).toBeHidden();
  expect(await status(request, server.address, key)).toBe(401);
});

test('an owner says whether the files of a project are kept', async ({ visit }) => {
  const page = await visit('keys-maja', '/keys-maja/keys');
  await expect(page.getByText('7 days after their last use')).toBeHidden();
  await makeProject(page, 'shop-web');
  await expect(page.getByText('7 days after their last use')).toBeVisible();
  const keeps = page.getByLabel('Keep the files of shop-web');
  const isKept = () => page.evaluate(async () => (await (await fetch('/v1/accounts/keys-maja/projects')).json())[0].keeps_files);
  await expect(keeps).toBeChecked();
  await keeps.click();
  await expect(page.getByText('The files of shop-web are not kept, and those that were are deleted')).toBeVisible();
  expect(await isKept()).toBe(false);
  await page.reload();
  await expect(keeps).not.toBeChecked();
  await keeps.click();
  await expect(page.getByText('The files of shop-web are kept')).toBeVisible();
  expect(await isKept()).toBe(true);

  // What is shown is what the server has.
  await page.route('**/projects/shop-web', route => route.fulfill({ status: 503, json: { error: 'the storage does not answer' } }));
  await keeps.click();
  await expect(page.getByText('the storage does not answer')).toBeVisible();
  await expect(keeps).toBeChecked();
});

test('members make keys, viewers see projects, and keys stop with whoever made them', async ({ visit, server, request }) => {
  const owner = await visit('keys-sara', '/new-team');
  await makeTeam(owner, 'keys-mill');
  await owner.goto(`${server.address}/keys-mill/keys`);
  await makeProject(owner, 'shop-web');
  await makeKey(owner, 'of-sara');

  const member = await visit('keys-vera', '/keys-vera/keys');
  // As the page for people does it, which people.spec.ts tests.
  const link = await owner.evaluate(async () => {
    const invite = { who: 'keys-vera', how: 'stand-in', role: 'member' };
    return (await (await fetch('/v1/accounts/keys-mill/invitations', { method: 'POST', body: JSON.stringify(invite) })).json()).link;
  });
  await member.goto(link);
  await member.getByRole('button', { name: 'Join as keys-vera' }).click();
  await expect(title(member)).toHaveText('2 people');
  await member.goto(`${server.address}/keys-mill/keys`);
  const key = await makeKey(member, 'of-vera');
  await expect(member.getByRole('button', { name: 'Withdraw of-vera' })).toBeVisible();
  await expect(member.getByRole('button', { name: 'Withdraw of-sara' })).toHaveCount(0);
  await expect(member.getByRole('button', { name: 'Delete shop-web' })).toHaveCount(0);
  await expect(member.getByText('files are kept', { exact: true })).toBeVisible();
  await expect(member.getByRole('checkbox')).toHaveCount(0);

  await owner.goto(`${server.address}/keys-mill/people`);
  await expect(owner.getByText('made the key of-vera')).toBeVisible();
  // With the keyboard: selectOption() says twice that something changed.
  await owner.getByLabel('Role of keys-vera').press('v');
  await expect(owner.getByRole('dialog')).toContainText('of-vera, for shop-web');
  await owner.getByRole('dialog').getByRole('button', { name: 'No' }).click();
  await expect(owner.getByLabel('Role of keys-vera')).toHaveValue('member');
  expect(await status(request, server.address, key)).toBe(200);
  await owner.getByLabel('Role of keys-vera').press('v');
  await owner.getByRole('dialog').getByRole('button', { name: 'Make a viewer' }).click();
  await expect(owner.getByText('keys-vera is now a viewer')).toBeVisible();
  expect(await status(request, server.address, key)).toBe(401);

  await member.reload();
  await expect(title(member)).toHaveText('1 project');
  // Nobody told them how many keys there are.
  await expect(member.getByRole('main')).not.toContainText(/\d keys?/);
  await expect(member.getByText('Members of the team make projects, and keys for them.')).toBeVisible();
  await expect(member.getByRole('button', { name: /Make the/ })).toHaveCount(0);
});

test('a name of any length stays in its place, and one that is too long says so', async ({ visit }) => {
  const long = 'donaudampfschifffahrtsgesellschaftsmuet';
  const page = await visit('keys-dora', '/keys-dora/keys');
  await page.getByLabel('New project').fill(`${long}z`);
  await page.getByRole('button', { name: 'Make the project' }).click();
  expect(await page.getByLabel('New project').evaluate((field: HTMLInputElement) => [field.value.length, field.validity.patternMismatch])).toEqual([40, true]);
  await makeProject(page, long);
  await makeKey(page, long);
  await page.reload();
  await expect(title(page)).toHaveText('1 project, 1 key');
  for (const [width, height] of [[1440, 1024], [390, 844]]) {
    await page.setViewportSize({ width, height });
    await looksGood(page, 'long-keys');
  }
});
