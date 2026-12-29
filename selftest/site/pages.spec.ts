// The site as it is built: there is a page for everything, and each fits a phone and a desktop, light and dark.
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { test as base, expect } from 'everytest';
import { CATALOG, PAGES, ROOT, read } from './docs';

const FOLDERS = ['.', 'docs', 'plugins'];
const PATHS = ['', 'compare/', 'docs/', ...PAGES.slice(1).map((page) => `docs/${page}/`), 'plugins/', ...CATALOG.map(({ id }) => `plugins/${id}/`)];

const test = base.extend<{}, { site: string }>({
  site: [async ({}, use) => {
    const { execFileSync } = await import('node:child_process');
    const site = mkdtempSync('/tmp/everytest-dist-');
    execFileSync('node', [join(ROOT, 'site/build.mjs')], { env: { ...process.env, SITE_OUT: site } });
    await use(site);
    rmSync(site, { recursive: true });
  }, { scope: 'worker' }],
});

test('there is a page for everything that is checked here', async ({ site }) => {
  const built = FOLDERS.flatMap((folder) =>
    readdirSync(join(site, folder)).filter((name) => existsSync(join(site, folder, name, 'index.html'))).map((name) => `${folder}/${name}/`.replace('./', '')));
  expect(['', ...built].sort()).toEqual([...PATHS].sort());
});

test('every page names its address on everytest.dev', async ({ site }) => {
  for (const path of PATHS) {
    const page = readFileSync(join(site, path, 'index.html'), 'utf8');
    expect(page).toContain(`<link rel="canonical" href="https://everytest.dev/${path}">`);
    expect(page).toContain(`<meta property="og:url" content="https://everytest.dev/${path}">`);
    const [, picture] = page.match(/<meta property="og:image" content="https:\/\/everytest\.dev\/([^"]+)">/)!;
    expect(existsSync(join(site, picture)), picture).toBe(true);
  }
});

/** The guides for people who come from another tool answer the same questions, in this order. */
const GUIDE = ['Change one command', 'What runs unchanged', 'What we compared', 'What does not run yet', 'Go further'];

test('the guides from other tools all have the same parts', () => {
  const { pages } = JSON.parse(read('site/docs/order.json')).find(({ title }) => title === 'Coming from');
  for (const page of pages) {
    const text = read(`site/docs/${page}.md`);
    expect([...text.matchAll(/^## (.*)$/gm)].map(([, title]) => title), page).toEqual(GUIDE);
    // "Both passed" proves little, so a table says what was looked at besides the result.
    expect(text, page).toContain('| What | Same result | Same effect |');
  }
});

const TYPES = { html: 'text/html', css: 'text/css', js: 'text/javascript', json: 'application/json', svg: 'image/svg+xml', jpg: 'image/jpeg', webp: 'image/webp' };

for (const [width, theme] of [[390, 'light'], [720, 'dark'], [1440, 'light'], [1440, 'dark']] as const) {
  test(`every page fits ${width} pixels, ${theme}`, async ({ site, page }) => {
    const problems: string[] = [];
    page.on('pageerror', (error) => problems.push(`${page.url()}: ${error.message}`));
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
    await page.setViewportSize({ width, height: 900 });
    await page.route('**/*', async (route) => {
      const url = new URL(route.request().url());
      if (url.hostname !== 'site.test') return route.abort();
      const file = join(site, url.pathname.endsWith('/') ? `${url.pathname}index.html` : url.pathname);
      await route.fulfill({ body: readFileSync(file), contentType: TYPES[file.split('.').pop()!] });
    });
    for (const path of PATHS) {
      await page.goto(`http://site.test/${path}`);
      expect(await page.locator('html').getAttribute('data-theme')).toBe(theme);
      const wide = await page.evaluate(() => {
        for (const part of document.querySelectorAll<HTMLElement>('[hidden]')) if (part.dataset.way) part.hidden = false;
        const scrolls = [...document.querySelectorAll('pre')].filter((code) => code.scrollWidth > code.clientWidth + 1);
        const found = scrolls.map((code) => `code scrolls: ${code.textContent!.slice(0, 60)}`);
        if (document.documentElement.scrollWidth > innerWidth) found.push('the page is wider than the window');
        return found;
      });
      problems.push(...wide.map((problem) => `${path}: ${problem}`));
    }
    expect(problems).toEqual([]);
  });
}
