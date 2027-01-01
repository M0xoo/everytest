import { test, expect, type Frame } from '@playwright/test';

const FORM = 'iframe[title="Form"]';

test.beforeEach(async ({ page }) => {
  await page.goto('/frames');
});

test('finds and uses what is in a frame', async ({ page }) => {
  const frame = page.frameLocator(FORM);
  await frame.getByLabel('Name').fill('Ada');
  await frame.getByLabel('Agree').check();
  await frame.locator('button', { hasText: 'Send' }).click();
  await expect(frame.getByRole('status')).toHaveText('Hello Ada!');
  await expect(frame.locator('li')).toHaveCount(3);
  await expect(page.locator('li')).toHaveCount(0);
  expect(await frame.locator('ul').locator('li').allTextContents()).toEqual(['One', 'Two', 'Three']);
});

test('goes from elements to their frames and back', async ({ page }) => {
  const frames = page.locator('iframe');
  await expect(frames.first().contentFrame().locator('h1')).toHaveCount(0);
  await expect(page.frameLocator('iframe').nth(1).locator('b')).toHaveText('inner');
  await expect(page.frameLocator('iframe').last().owner()).toHaveAttribute('title', 'Sandboxed');
  await expect(frames.last().contentFrame().getByText('alone')).toBeVisible();
});

test('goes into frames of frames', async ({ page }) => {
  const nested = page.locator('#outside').frameLocator('[title=Outer]').frameLocator('iframe').locator('i');
  await expect(nested).toHaveText('innermost');
});

test('knows the frames there are', async ({ page }) => {
  await expect(page.frameLocator(FORM).locator('form')).toBeVisible();
  const main = page.mainFrame();
  expect(page.frames()[0]).toBe(main);
  expect(main.parentFrame()).toBe(null);
  expect(main.url()).toBe(page.url());
  expect(page.frames().length).toBe(6);

  const form = page.frame('form')!;
  expect(form.name()).toBe('form');
  expect(form).toBe(page.frame({ url: /\/form$/ }));
  expect(form.parentFrame()).toBe(main);
  expect(form.page()).toBe(page);
  expect(main.childFrames().map((frame: Frame) => frame.name())).toContain('form');
  expect(page.frame('nothing')).toBe(null);
});

test('works with the document of a frame', async ({ page }) => {
  await expect(page.frameLocator(FORM).locator('form')).toBeVisible();
  const form = page.frame({ name: 'form' })!;
  expect(await form.title()).toBe('Conformance');
  expect(await form.evaluate((extra) => document.querySelectorAll('li').length + extra, 4)).toBe(7);
  expect(await form.$$eval('li', (items) => items.length)).toBe(3);
  await form.fill('#who', 'Grace');
  await form.getByRole('button', { name: 'Send' }).click();
  await expect(form.locator('#done')).toHaveText('Hello Grace?');
  await form.waitForFunction(() => document.querySelector('#done')!.textContent!.includes('Grace'));

  await form.goto('/');
  await form.waitForLoadState();
  await expect(form.getByRole('heading')).toHaveText('Home');
  expect(form.url()).toMatch(/4197\/$/);
  await form.getByRole('link', { name: 'Form' }).click();
  await form.waitForURL('**/form');
  expect(page.url()).toMatch(/frames$/);
});

test('waits for a frame', async ({ page }) => {
  const late = page.frameLocator('#late');
  await expect(late.locator('b')).not.toBeVisible();
  await page.evaluate(() => setTimeout(() => {
    const frame = document.createElement('iframe');
    Object.assign(frame, { id: 'late', srcdoc: '<b>late</b>' });
    document.body.prepend(frame);
  }, 100));
  await late.locator('b').click();
  await expect(late.locator('b')).toHaveText('late');
  await page.locator('#late').evaluate((frame) => frame.remove());
  await expect(late.locator('b')).toBeHidden();
});

test('looks again which frame matches', async ({ page }) => {
  const shown = page.frameLocator('.shown');
  await page.setContent(`<iframe id="old" class="shown" srcdoc="<p>old</p>"></iframe>
    <iframe id="new" srcdoc="<button onclick='this.textContent += 1'>New</button>"></iframe>`);
  const swap = (after: number) => page.evaluate((after) => setTimeout(() => {
    for (const frame of document.querySelectorAll('iframe')) frame.classList.toggle('shown');
  }, after), after);
  await swap(700);
  await shown.getByRole('button').click();
  await expect(shown.getByRole('button')).toHaveText('New1');
  // The check is there first, and has time enough on a busy machine.
  const check = expect(shown.locator('p')).toHaveText('old', { timeout: 10_000 });
  await swap(200);
  await check;
});

test('hears about frames', async ({ page }) => {
  const heard: string[] = [];
  page.on('frameattached', () => heard.push('attached'));
  page.on('framedetached', (frame) => heard.push(`detached ${frame.isDetached()}`));
  await page.evaluate(() => {
    const frame = document.createElement('iframe');
    document.body.append(frame);
    frame.remove();
  });
  await expect.poll(() => heard).toEqual(['attached', 'detached true']);
});

test('tells which frame asks', async ({ page }) => {
  const asked: [boolean, boolean][] = [];
  page.on('request', (request) => asked.push([request.frame() === page.mainFrame(), request.isNavigationRequest()]));
  await page.reload();
  expect(asked[0]).toEqual([true, true]);
  expect(asked).toContainEqual([false, true]);
});

test('fails for more than one frame', async ({ page }) => {
  test.fail();
  await page.frameLocator('iframe').locator('li').first().click({ timeout: 500 });
});

test('fails for what is no frame', async ({ page }) => {
  test.fail();
  await page.frameLocator('#outside').locator('li').first().click({ timeout: 500 });
});

test('answers with the response a frame came with', async ({ page }) => {
  const frame = page.frames()[1];
  const response = await frame.goto('/form');
  expect(response!.status()).toBe(200);
  expect(response!.frame() === frame).toBe(true);
});
