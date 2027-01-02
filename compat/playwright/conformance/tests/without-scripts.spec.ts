import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { test, expect } from '@playwright/test';

// What the server gets is what the browser did, whoever drives it.
test.use({ javaScriptEnabled: false });
test.describe.configure({ timeout: 10_000 });

const received: string[] = [];
const server = createServer((request, response) => {
  response.setHeader('content-type', 'text/html');
  if (request.url === '/around') return response.end('<p>Around</p><iframe src="/" height="400"></iframe>');
  if (request.method === 'GET') {
    return response.end(`<style>#hint { display: none } #more:hover + #hint { display: block }</style>
      <form method="post"><label>Name <input name="name"></label><label><input type="checkbox" name="news"> News</label>
      <label><input type="checkbox" name="old" checked> Old</label>
      <label>Size <select name="size"><option>S</option><option>M</option></select></label>
      <button name="by" value="button">Send</button></form><b id="more">More</b><p id="hint">A hint</p>
      <noscript><b id="without">No scripts here</b></noscript><i>-</i><script>document.querySelector('i').textContent = 'a script ran'</script>`);
  }
  let body = '';
  request.on('data', (part) => (body += part)).on('end', () => {
    received.push(body);
    response.end('<h1>Thank you</h1>');
  });
});
let address = '';
test.beforeAll(async () => {
  await new Promise<void>((done) => server.listen(0, done));
  address = `http://localhost:${(server.address() as AddressInfo).port}/`;
});
test.afterAll(() => void server.close());
test.beforeEach(async ({ page }) => {
  received.length = 0;
  await page.goto(address);
});

test('fills, checks, selects and clicks', async ({ page }) => {
  await page.getByLabel('Name').fill('Ada');
  await page.getByLabel('News').check();
  await page.getByLabel('Old').uncheck();
  await page.getByLabel('Size').selectOption('M');
  await page.getByRole('button', { name: 'Send' }).click();
  await expect(page.getByRole('heading')).toHaveText('Thank you');
  expect(received).toEqual(['name=Ada&news=on&size=M&by=button']);
});

test('types and presses', async ({ page }) => {
  await page.getByLabel('Name').pressSequentially('Bo');
  await page.getByLabel('Name').press('Enter');
  await expect(page.getByRole('heading')).toBeVisible();
  expect(received).toEqual(['name=Bo&old=on&size=S&by=button']);
});

test('hovers', async ({ page }) => {
  await expect(page.locator('#hint')).toBeHidden();
  await page.locator('#more').hover();
  await expect(page.locator('#hint')).toBeVisible();
});

test('shows what is for pages without scripts', async ({ page }) => {
  await expect(page.locator('#without')).toBeVisible();
  await expect(page.locator('#without')).toHaveText('No scripts here');
  await expect(page.locator('i')).toHaveText('-');
});

test('does so in a frame', async ({ page }) => {
  await page.goto(`${address}around`);
  const frame = page.frameLocator('iframe');
  await frame.getByLabel('Name').fill('Ada');
  await frame.getByLabel('News').check();
  await frame.getByRole('button', { name: 'Send' }).click();
  await expect(frame.getByRole('heading')).toHaveText('Thank you');
  expect(received).toEqual(['name=Ada&news=on&old=on&size=S&by=button']);
});

test.describe('with a finger', () => {
  test.use({ hasTouch: true });
  test('taps', async ({ page }) => {
    await page.getByLabel('News').tap();
    await page.getByRole('button', { name: 'Send' }).tap();
    await expect(page.getByRole('heading')).toHaveText('Thank you');
    expect(received).toEqual(['name=&news=on&old=on&size=S&by=button']);
  });
});
