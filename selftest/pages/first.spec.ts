// The first page after signing in, on the real server, for somebody who has sent nothing yet.
import { looksGood, SCHEMES, SIZES } from './looks';
import { expect, makeKey, makeProject, makeTeam, test, title } from './people';

test('says that nothing has been sent, and goes through the steps', async ({ visit, server }) => {
  const page = await visit('first-ada', '/');
  await expect(title(page)).toHaveText('Nothing has been sent yet');
  const steps = page.locator('.todo li');
  await expect(steps.getByRole('heading')).toHaveText(['Make a project', 'Make a key for it', 'Run your tests with the key']);
  await page.getByRole('link', { name: 'Make a project' }).click();
  await makeProject(page, 'shop-web');

  await page.goto(`${server.address}/`);
  await expect(steps.getByRole('heading')).toHaveText(['Make a project done', 'Make a key for it', 'Run your tests with the key']);
  await page.getByRole('link', { name: 'Make a key' }).click();
  await makeKey(page, 'nightly');

  await page.goto(`${server.address}/`);
  await expect(steps.getByRole('heading')).toHaveText(['Make a project done', 'Make a key for it done', 'Run your tests with the key']);
  await page.getByRole('link', { name: 'Runs' }).click();
  await expect(title(page)).toHaveText('Nothing has been sent yet');
});

test('a viewer gets no steps that they cannot do', async ({ visit, server }) => {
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
  await expect(viewer.getByText('A member of first-party sends the first run.')).toBeVisible();
  await expect(viewer.locator('.todo')).toHaveCount(0);
});

for (const [width, height] of SIZES) {
  for (const colorScheme of SCHEMES) {
    test(`fits ${width} pixels, ${colorScheme}`, async ({ visit }) => {
      const page = await visit(`first-${colorScheme}-${width}`, '/', { viewport: { width, height }, colorScheme });
      await expect(title(page)).toHaveText('Nothing has been sent yet');
      await looksGood(page, 'first');
    });
  }
}
