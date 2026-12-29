// Playwright's own tools read the traces: its command line, and its trace viewer.
import fs from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { test as base, expect } from 'everytest';

const everytest = process.env.EVERYTEST_UNDER_TEST;
const PLAYWRIGHT = join(__dirname, '../../compat/playwright/conformance/node_modules/playwright-core');
const TYPES = { html: 'text/html', js: 'text/javascript', css: 'text/css', svg: 'image/svg+xml', ttf: 'font/ttf', zip: 'application/zip' };

const SPEC = `import { test, expect } from 'everytest';
test('orders', async ({ page }) => {
  await page.setContent('<h1>Shop</h1><button onclick="this.textContent = \\'Ordered\\'; throw new TypeError(\\'no receipt\\')">Order</button>');
  await page.getByRole('button').click();
  await expect(page.getByText('Thank you')).toBeVisible();
});
`;

const test = base.extend<{ archive: string; viewer: string }>({
  /** The trace of a test that clicks a button and then fails. */
  archive: async ({ terminal }, use, info) => {
    if (!everytest) throw new Error('EVERYTEST_UNDER_TEST has to be the path of the build to test');
    fs.mkdirSync(info.outputDir, { recursive: true });
    fs.writeFileSync(info.outputPath('orders.spec.ts'), SPEC);
    const config = info.outputPath('inner.config.ts');
    fs.writeFileSync(config, "export default { testDir: '.', expect: { timeout: 500 }, use: { trace: 'on' } };");
    const { exitCode } = await terminal.exec([everytest, 'check', '--no-session', '--config', config, '--output', info.outputPath('made')]);
    expect(exitCode).toBe(1);
    await use(info.outputPath('made', 'orders-orders', 'trace.zip'));
  },
  /** The address of the viewer, which finds the files of this test next to it. */
  viewer: async ({}, use, info) => {
    if (!fs.existsSync(PLAYWRIGHT)) throw new Error('Playwright is missing: npm install, in compat/playwright/conformance');
    const server = createServer((request, response) => {
      const { pathname } = new URL(request.url!, 'http://localhost');
      const file = pathname.startsWith('/made/') ? info.outputPath(pathname.slice(1)) : join(PLAYWRIGHT, 'lib/vite/traceViewer', pathname);
      if (!fs.existsSync(file)) return response.writeHead(404).end();
      response.writeHead(200, { 'content-type': TYPES[file.split('.').at(-1)!] ?? 'application/octet-stream' }).end(fs.readFileSync(file));
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    await use(`http://127.0.0.1:${(server.address() as any).port}/index.html?trace=/made/`);
    server.close();
  },
});

test("Playwright's command line reads a trace", async ({ terminal, archive }, info) => {
  const read = async (...args: string[]) => {
    const { stdout, stderr, exitCode } = await terminal.exec(['node', join(PLAYWRIGHT, 'cli.js'), 'trace', ...args], { cwd: info.outputDir });
    expect(exitCode, stderr).toBe(0);
    return stdout;
  };
  await read('open', archive);
  const actions = JSON.parse(await read('actions', '--json'));
  expect(actions.filter(({ title }) => /click/i.test(title)).map(({ status }) => status)).toEqual(['passed']);
  expect(actions.filter(({ title }) => /toBeVisible/.test(title)).map(({ status }) => status)).toEqual(['failed']);
  const errors = JSON.parse(await read('errors', '--json'));
  const told = errors.map(({ message }) => message).join('\n');
  expect(told).toContain('toBeVisible');
  // What went wrong in the page.
  expect(told).toContain('no receipt');
});

test("Playwright's trace viewer shows a trace", async ({ page, archive, viewer }) => {
  expect(fs.existsSync(archive)).toBe(true);
  await page.goto(`${viewer}orders-orders/trace.zip`);
  await page.locator('.action-title', { hasText: /click/i }).first().click();
  // The page as it was after the click.
  await page.getByRole('tab', { name: 'After' }).click();
  // The viewer loads it in a second frame, and then shows that one instead.
  await expect(async () => {
    await expect(page.frameLocator('iframe.snapshot-visible').getByRole('button')).toHaveText('Ordered', { timeout: 500 });
  }).toPass({ timeout: 10_000 });
});

test("Playwright's trace viewer refuses what is no trace", async ({ page, viewer }, info) => {
  fs.mkdirSync(info.outputPath('made'), { recursive: true });
  fs.writeFileSync(info.outputPath('made', 'trace.zip'), 'no trace');
  await page.goto(`${viewer}trace.zip`);
  await expect(page.getByText(/Could not load trace/)).toBeVisible();
  await expect(page.locator('.action-title')).toHaveCount(0);
});
