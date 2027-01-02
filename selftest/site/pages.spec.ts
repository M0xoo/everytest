// The site as it is built: there is a page for everything, and each fits a phone and a desktop, light and dark.
import { cpSync, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test as base, expect, type Page } from 'everytest';
import { CATALOG, FEATURES, PAGES, ROOT, read } from './docs';

const FOLDERS = ['.', 'docs', 'plugins'];
const PATHS = ['', ...(FEATURES.compare ? ['compare/'] : []), 'docs/', ...PAGES.slice(1).map((page) => `docs/${page}/`), 'plugins/', ...CATALOG.map(({ id }) => `plugins/${id}/`)];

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

test('search engines find every page, and the proofs that the site is ours', async ({ site }) => {
  const file = (name: string) => readFileSync(join(site, name), 'utf8');
  expect(file('robots.txt')).toBe('User-agent: *\nAllow: /\n\nSitemap: https://everytest.dev/sitemap.xml\n');
  const listed = [...file('sitemap.xml').matchAll(/<loc>(.*?)<\/loc>/g)].map(([, address]) => address);
  expect(listed.sort()).toEqual(PATHS.map((path) => `https://everytest.dev/${path}`).sort());
  expect(file('googleed01775f8351ca5c.html')).toBe('google-site-verification: googleed01775f8351ca5c.html');
  expect(file('7702f100eaecb95daab12ff31d6c670f.txt')).toBe('7702f100eaecb95daab12ff31d6c670f');
  const [, facts] = file('index.html').match(/<script type="application\/ld\+json">(.*?)<\/script>/)!;
  expect(JSON.parse(facts)['@graph'].map((fact: { '@type': string; url: string }) => [fact['@type'], fact.url])).toEqual([
    ['WebSite', 'https://everytest.dev/'], ['SoftwareApplication', 'https://everytest.dev/']]);
});

test('what is not there yet leaves no trace, and what is shown needs its pictures', async ({ terminal }) => {
  const copy = mkdtempSync('/tmp/everytest-site-');
  cpSync(join(ROOT, 'site'), join(copy, 'site'), { recursive: true, filter: (file) => !/site\/(node_modules|dist)|shots\/teams-/.test(file) });
  symlinkSync(join(ROOT, 'site/node_modules'), join(copy, 'site/node_modules'));
  for (const file of ['bench/board.json', 'container/compose.yml', 'install.ps1', 'install.sh', 'examples/order']) cpSync(join(ROOT, file), join(copy, file), { recursive: true });
  const build = (features: Record<string, boolean>, show = '') => {
    writeFileSync(join(copy, 'site/src/features.json'), JSON.stringify(features));
    return terminal.exec(['node', join(copy, 'site/build.mjs')], { env: { SITE_SHOW: show } });
  };
  const home = () => readFileSync(join(copy, 'site/dist/index.html'), 'utf8');
  try {
    const none = { compare: false, studio: false, 'earlier-runs': false, profiler: false, teams: false };
    expect((await build(none)).exitCode).toBe(0);
    expect(home()).not.toMatch(/studio|profiler|teams|shots\/|\{\{/i);
    expect(home()).toContain('carry on from that step');
    expect(existsSync(join(copy, 'site/dist/docs/teams'))).toBe(false);
    expect(home()).not.toContain('compare/');
    expect(readdirSync(join(copy, 'site/dist')).filter((name) => name.startsWith('compare'))).toEqual([]);
    expect(readFileSync(join(copy, 'site/dist/search.json'), 'utf8')).not.toContain('compare/');

    const compare = await build(none, 'compare');
    expect(compare.exitCode).toBe(0);
    expect(compare.stdout).not.toContain('is not shown');
    expect(home().match(/href="\.\/compare\/"/g)).toHaveLength(2);
    expect(existsSync(join(copy, 'site/dist/compare/index.html'))).toBe(true);

    expect((await build(none, 'studio,teams')).exitCode).toBe(0);
    expect(home().match(/<button aria-pressed="\w+" data-way="(studio|profiler|teams)">/g)).toHaveLength(2);
    expect(home()).not.toMatch(/profiler|an older one/i);
    expect(home()).toContain('carry on from that step');

    expect((await build(none, 'teams')).exitCode).toBe(0);
    expect(home()).toContain('teams-run, light');
    expect(home()).not.toContain('Choose what to see');

    const { exitCode, stderr } = await build({ ...none, teams: true });
    expect(exitCode).toBe(1);
    expect(stderr).toContain('shots/teams-fix-light.webp is not there');
  } finally {
    rmSync(copy, { recursive: true });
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

const TYPES = { html: 'text/html', css: 'text/css', js: 'text/javascript', json: 'application/json', svg: 'image/svg+xml', jpg: 'image/jpeg', webp: 'image/webp', woff2: 'font/woff2' };

const serve = (page: Page, site: string) => page.route('**/*', async (route) => {
  const url = new URL(route.request().url());
  if (url.hostname !== 'site.test') return route.abort();
  const file = join(site, url.pathname.endsWith('/') ? `${url.pathname}index.html` : url.pathname);
  await route.fulfill({ body: readFileSync(file), contentType: TYPES[file.split('.').pop()!] });
});

for (const width of [390, 900, 1440]) {
  test(`the cards of the plugins show all that is in them, ${width} pixels`, async ({ page, site }) => {
    await page.setViewportSize({ width, height: 900 });
    await serve(page, site);
    await page.goto('http://site.test/plugins/');
    const cards = page.locator('.card .printed');
    await expect(cards).toHaveCount(CATALOG.filter((plugin) => !plugin.picture).length);
    // Each name and sentence is inside of its card, under the picture.
    expect(await page.locator('.card').evaluateAll((all) => all.filter((card) => {
      const edge = card.getBoundingClientRect().bottom, parts = [...card.children].map((part) => part.getBoundingClientRect());
      return parts.some(({ top, bottom }, i) => bottom > edge || (i > 0 && top < parts[i - 1].bottom));
    }).map((card) => card.textContent))).toEqual([]);
    // With larger letters a word may break. As the page comes, none has to.
    await page.addStyleTag({ content: '.printed { overflow-wrap: normal !important }' });
    expect(await cards.evaluateAll((all) => all.filter((card) => card.scrollHeight > card.clientHeight || card.scrollWidth > card.clientWidth).map((card) => card.textContent))).toEqual([]);
  });
}

for (const width of [390, 1440]) {
  test(`the names above the large picture change it, and the page keeps its height, ${width} pixels`, async ({ page, terminal }) => {
    const site = mkdtempSync('/tmp/everytest-dist-');
    try {
      await terminal.exec(['node', join(ROOT, 'site/build.mjs')], { env: { SITE_OUT: site, SITE_SHOW: 'studio,earlier-runs,profiler,teams' } });
      await page.setViewportSize({ width, height: 900 });
      await serve(page, site);
      await page.goto('http://site.test/');
      const height = () => page.evaluate(() => document.documentElement.scrollHeight);
      const before = await height();
      for (const [name, head] of [['Profiler', 'It was slow. Here is why.'], ['Teams', 'It failed. Here is why.'], ['Studio', 'It failed. Here is why.']]) {
        await page.locator('#look').getByRole('button', { name }).press('Enter');
        await expect(page.locator('#look .view:visible')).toHaveCount(1);
        await expect(page.locator('#look').getByRole('heading', { level: 2 })).toHaveText(head);
        await expect(page.locator('#look').getByRole('link', { name: `${name} guide` })).toBeVisible();
        expect(await height()).toBe(before);
      }
    } finally {
      rmSync(site, { recursive: true });
    }
  });
}

for (const [width, theme, text = 100] of [[390, 'light'], [720, 'dark'], [1440, 'light'], [1440, 'dark'], [390, 'dark', 200]] as const) {
  test(`every page fits ${width} pixels, ${theme}, text at ${text} %`, async ({ site, page }) => {
    const problems: string[] = [];
    page.on('pageerror', (error) => problems.push(`${page.url()}: ${error.message}`));
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' });
    await page.setViewportSize({ width, height: 900 });
    await serve(page, site);
    for (const path of PATHS) {
      await page.goto(`http://site.test/${path}`);
      expect(await page.locator('html').getAttribute('data-theme')).toBe(theme);
      await page.addStyleTag({ content: `html { font-size: ${text}% }` });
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
