import { expect, test } from '@playwright/test';

const PORT = 9377;
// Only a browser with windows shows which page is in front, and nobody wants those on their own screen.
test.skip(process.platform !== 'linux' || !process.env.DISPLAY, 'needs a screen');
test.use({ headless: false, channel: 'chrome', launchOptions: { args: [`--remote-debugging-port=${PORT}`] } });

test('brings a page to the front', async ({ page, context, request }) => {
  test.setTimeout(15_000);
  // The browser tells others about its pages in the order in which they were in front.
  const listed = async () => {
    const targets: { type: string; url: string }[] = await (await request.get(`http://127.0.0.1:${PORT}/json/list`)).json();
    return targets.filter(({ type, url }) => type === 'page' && url.includes('/form?')).map(({ url }) => url.split('?')[1]);
  };
  await page.goto('/form?first');
  const other = await context.newPage();
  await other.goto('/form?second');
  // It says so a moment after it did it.
  await expect.poll(listed, { timeout: 5_000 }).toEqual(['second', 'first']);
  await page.bringToFront();
  await expect.poll(listed, { timeout: 5_000 }).toEqual(['first', 'second']);
  await other.bringToFront();
  await expect.poll(listed, { timeout: 5_000 }).toEqual(['second', 'first']);
});
