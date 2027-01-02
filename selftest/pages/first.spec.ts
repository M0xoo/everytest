// The first page after signing in, on the real server, for somebody who has sent nothing yet.
import { looksGood, SCHEMES, SIZES } from './looks';
import { expect, makeProject, makeTeam, test, title } from './people';

const command = page => page.locator('.sends code');
const none = page => page.getByRole('heading', { name: 'No runs yet' });

test('has the one command that sends a run, and makes the key for it', async ({ visit, server }) => {
  const page = await visit('first-ada', '/');
  await expect(none(page)).toBeVisible();
  // No command to copy before it works.
  await expect(page.locator('.command')).toHaveCount(0);
  await page.getByRole('textbox').fill('shop-web');
  await page.getByRole('button', { name: 'Make its key' }).click();
  await expect(command(page)).toHaveText(/^EVERYTEST_SERVER=\S+ EVERYTEST_KEY=everytest_key_[\w-]+ everytest check$/);
  await expect(page.locator('.way')).toContainText('curl -fsSL https://everytest.dev/install.sh | sh');
  await expect(page.getByText('The key is in the command, and is shown only now.')).toBeFocused();

  // The key is gone, the project is not.
  await page.reload();
  await expect(command(page)).toHaveText(/^EVERYTEST_SERVER=\S+ EVERYTEST_KEY=YOUR_KEY everytest check$/);
  await expect(page.getByText('This project has a key.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Make another key' })).toBeVisible();
  await expect(page.getByRole('combobox').locator('option')).toHaveText(['shop-web']);
  await page.getByRole('link', { name: 'Projects and keys' }).click();
  await expect(title(page)).toHaveText('1 project, 1 key');
});

test('a project that is made elsewhere can be chosen', async ({ visit, server }) => {
  const page = await visit('first-zoe', '/first-zoe/keys');
  await makeProject(page, 'shop-web');
  await expect(page.getByRole('navigation', { name: 'Projects' }).getByRole('link', { name: 'shop-web' })).toBeVisible();
  await makeProject(page, 'shop-api');
  await page.goto(`${server.address}/`);
  await expect(page.getByRole('combobox').locator('option')).toHaveCount(2);
  await expect(page.getByRole('button', { name: 'Make its key' })).toBeVisible();
  await expect(command(page)).toHaveCount(0);
});

test('a viewer gets nothing that they cannot do', async ({ visit, server }) => {
  const owner = await visit('first-ines', '/new-team');
  await makeTeam(owner, 'first-party');
  const link = await owner.evaluate(async () => {
    const invite = { who: 'first-ben', how: 'stand-in', role: 'viewer' };
    return (await (await fetch('/v1/accounts/first-party/invitations', { method: 'POST', body: JSON.stringify(invite) })).json()).link;
  });
  const viewer = await visit('first-ben', new URL(link).pathname);
  await viewer.getByRole('button', { name: 'Join as first-ben' }).click();
  await expect(title(viewer)).toHaveText('2 people');
  await viewer.goto(`${server.address}/first-party`);
  await expect(viewer.getByText('A member of first-party sends the first one.')).toBeVisible();
  await expect(viewer.locator('form, .way')).toHaveCount(0);
});

for (const [width, height] of SIZES) {
  for (const colorScheme of SCHEMES) {
    test(`fits ${width} pixels, ${colorScheme}`, async ({ visit }) => {
      const page = await visit(`first-${colorScheme}-${width}`, '/', { viewport: { width, height }, colorScheme });
      await expect(none(page)).toBeVisible();
      await looksGood(page, 'first');
      await page.getByRole('textbox').fill('shop-web');
      await page.getByRole('button', { name: 'Make its key' }).click();
      await expect(command(page)).toBeVisible();
      await looksGood(page, 'first-made');
    });
  }
}
