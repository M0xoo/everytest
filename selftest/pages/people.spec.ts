// Teams in the browser, on the real server without anything in between: making one, inviting, joining, roles and leaving.
import { expect, test as base } from '../server/team';
import { looksGood, SCHEMES, SIZES } from './looks';

const test = base.extend<{ enter: (name: string, path: string, options?: object) => Promise<any> }>({
  /** A browser of somebody who signs in with their name at the service, and is at `path` then. */
  enter: async ({ browser, server }, use) => {
    const contexts: any[] = [];
    const problems: string[] = [];
    await use(async (name, path, options = {}) => {
      const context = await browser.newContext({ ...options, extraHTTPHeaders: { 'x-person': name } });
      contexts.push(context);
      const page = await context.newPage();
      page.on('pageerror', (error: Error) => problems.push(`${name}: ${error.message}`));
      await page.goto(`${server.address}/sign-in?page=${encodeURIComponent(path)}`);
      await page.getByRole('link', { name: 'Go on with The stand-in' }).click();
      await page.waitForURL(server.address + path);
      return page;
    });
    for (const context of contexts) await context.close();
    expect(problems).toEqual([]);
  },
});

const title = page => page.getByRole('heading', { level: 1 });

async function makeTeam(page, id: string) {
  await page.getByLabel('The name of the team').fill(id);
  await page.getByRole('button', { name: 'Make the team' }).click();
  await expect(title(page)).toHaveText(`${id} is made`);
}

/** Makes a link as an owner who is at the page of the team. */
async function invite(page, who: string, role = 'member', how = 'The stand-in'): Promise<string> {
  await page.getByLabel('Who', { exact: true }).fill(who);
  await page.getByLabel('How they sign in').selectOption({ label: how });
  await page.getByLabel('What they will be').selectOption(role);
  await page.getByRole('button', { name: 'Make the link' }).click();
  await expect(page.locator('.made')).toContainText(`Send this link to ${who}.`);
  return (await page.locator('.made code').textContent())!;
}

const path = (link: string) => new URL(link).pathname;

test('makes a team, and says so', async ({ enter }) => {
  const page = await enter('page-ada', '/new-team');
  await makeTeam(page, 'page-looms');
  await expect(title(page)).toBeFocused();
  await expect(page.getByLabel('The name of the team')).toBeHidden();
  await page.getByRole('link', { name: 'Invite people' }).click();
  await expect(title(page)).toHaveText('1 person');
  await expect(page.getByText('you, the only owner')).toBeVisible();
  // The only owner can neither leave nor become something else.
  await expect(page.getByRole('button', { name: 'Leave' })).toHaveCount(0);
  await expect(page.getByLabel('What page-ada is')).toHaveCount(0);

  await page.locator('.switch summary').click();
  await expect(page.getByRole('link', { name: 'Make a team' })).toHaveCount(0);
  await page.goto(new URL('/new-team', page.url()).href);
  await expect(title(page)).toHaveText('You have made a team already');
});

test('says why a team cannot be called this', async ({ enter }) => {
  const page = await enter('page-lin', '/new-team');
  await page.getByLabel('The name of the team').fill('runs');
  await page.getByRole('button', { name: 'Make the team' }).click();
  await expect(page.getByRole('alert')).toContainText('a team cannot be called "runs"');
  await expect(page.getByRole('button', { name: 'Make the team' })).toBeEnabled();
});

test('invites somebody, who joins with the link once', async ({ enter }) => {
  const owner = await enter('page-ines', '/new-team');
  await makeTeam(owner, 'page-party');
  await owner.getByRole('link', { name: 'Invite people' }).click();
  const link = await invite(owner, 'page-ben', 'viewer');
  await expect(title(owner)).toHaveText('1 person, 1 invited');

  const wrong = await enter('page-eve', path(link));
  await wrong.getByRole('button', { name: 'Join as page-eve' }).click();
  await expect(wrong.getByRole('alert')).toContainText('this invitation is for page-ben');
  await expect(wrong.getByRole('button', { name: 'Sign in as somebody else' })).toBeVisible();

  const guest = await enter('page-ben', path(link));
  await expect(title(guest)).toHaveText('page-ines invites you to page-party');
  await expect(guest.getByText('You will be a viewer.')).toBeVisible();
  await expect(guest.getByText('This invitation is for page-ben, with The stand-in.')).toBeVisible();
  await guest.getByRole('button', { name: 'Join as page-ben' }).click();
  await expect(title(guest)).toHaveText('2 people');
  await expect(guest.getByText('You are a viewer of page-party.')).toBeVisible();
  // Who is no owner changes nobody.
  await expect(guest.getByRole('heading', { name: 'Invite somebody' })).toBeHidden();
  await expect(guest.getByRole('button', { name: /Remove/ })).toHaveCount(0);

  await wrong.reload();
  await expect(title(wrong)).toHaveText('This invitation is over');
  await expect(wrong.getByText('A link works once, for 7 days')).toBeVisible();
  await guest.goto(link);
  await expect(title(guest)).toHaveText('You are in page-party');
});

test('takes an invitation back', async ({ enter }) => {
  const owner = await enter('page-mary', '/new-team');
  await makeTeam(owner, 'page-back');
  await owner.getByRole('link', { name: 'Invite people' }).click();
  const link = await invite(owner, 'somebody@tinmug.example', 'member', 'anywhere');
  const guest = await enter('page-pat', path(link));
  await expect(title(guest)).toHaveText('page-mary invites you to page-back');
  await owner.getByRole('button', { name: 'Take back the invitation of somebody@tinmug.example' }).click();
  await expect(title(owner)).toHaveText('1 person');
  await guest.getByRole('button', { name: 'Join as page-pat' }).click();
  await expect(title(guest)).toHaveText('This invitation is over');
});

test('changes a role, takes somebody out, and deletes the team', async ({ enter, server }) => {
  const owner = await enter('page-joan', '/new-team');
  await makeTeam(owner, 'page-crew');
  await owner.getByRole('link', { name: 'Invite people' }).click();
  const guest = await enter('page-theo', path(await invite(owner, 'page-theo')));
  await guest.getByRole('button', { name: 'Join as page-theo' }).click();
  await expect(title(guest)).toHaveText('2 people');

  await owner.reload();
  await owner.getByLabel('What page-theo is').selectOption('owner');
  await expect(owner.getByText('page-theo is now an owner')).toBeVisible();
  // With two owners either can go.
  await expect(owner.getByRole('button', { name: 'Leave' })).toBeVisible();
  await guest.reload();
  await expect(guest.getByText('You are an owner of page-crew.')).toBeVisible();

  await owner.getByRole('button', { name: 'Remove page-theo' }).click();
  await owner.getByRole('dialog').getByRole('button', { name: 'No' }).click();
  await expect(title(owner)).toHaveText('2 people');
  await owner.getByRole('button', { name: 'Remove page-theo' }).click();
  await owner.getByRole('dialog').getByRole('button', { name: 'Remove' }).click();
  await expect(title(owner)).toHaveText('1 person');
  await guest.reload();
  await expect(title(guest)).toHaveText('There is no such page');

  await owner.getByRole('button', { name: 'Delete the team' }).click();
  await owner.getByRole('dialog').getByRole('button', { name: 'Delete the team' }).click();
  await owner.waitForURL(`${server.address}/`);
  await owner.goto(`${server.address}/page-crew/people`);
  await expect(title(owner)).toHaveText('There is no such page');
});

for (const [width, height] of SIZES) {
  for (const colorScheme of SCHEMES) {
    test(`the pages of a team fit ${width} pixels, ${colorScheme}`, async ({ enter }) => {
      const id = `page-${colorScheme}-${width}`;
      const options = { viewport: { width, height }, colorScheme };
      const owner = await enter(`${id}-mara`, '/new-team', options);
      await looksGood(owner, 'new-team');
      await makeTeam(owner, id);
      await looksGood(owner, 'team-made');
      await owner.getByRole('link', { name: 'Invite people' }).click();
      const link = await invite(owner, `${id}-theo`);
      await looksGood(owner, 'team');
      const guest = await enter(`${id}-theo`, path(link), options);
      await expect(title(guest)).toContainText('invites you to');
      await looksGood(guest, 'invited');
    });
  }
}
