// Browsers of people who are signed in to the real server, without anything in between.
import { test as base, expect } from '../server/team';

export { expect };

export const test = base.extend<{ visit: (name: string, path: string, options?: object) => Promise<any> }>({
  /** A browser of somebody who signs in with their name at the service, and is at `path` then. */
  visit: async ({ browser, server }, use) => {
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

export const title = page => page.getByRole('heading', { level: 1 });

export async function makeTeam(page, id: string) {
  await page.getByLabel('The name of the team').fill(id);
  await page.getByRole('button', { name: 'Make the team' }).click();
  await expect(title(page)).toHaveText(`${id} is made`);
}

export async function makeProject(page, id: string) {
  await page.getByLabel('The name of the project').fill(id);
  await page.getByRole('button', { name: 'Make the project' }).click();
  await expect(page.getByRole('button', { name: `Delete ${id}` })).toBeVisible();
}

/** Makes a key for the project that is chosen, and answers with it. */
export async function makeKey(page, name: string): Promise<string> {
  await page.getByLabel('The name of the key').fill(name);
  await page.getByRole('button', { name: 'Make the key' }).click();
  await expect(page.locator('.made')).toContainText(`This is the key ${name}. Copy it now, it is shown once.`);
  return (await page.locator('.made code').textContent())!;
}
