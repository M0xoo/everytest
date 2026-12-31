// The site and the guide, as they are built.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { test, type Page } from 'everytest';
import { CATALOG, FEATURES, PAGES, ROOT } from '../site/docs';
import { everywhere } from './everywhere';

const TYPES = { html: 'text/html', css: 'text/css', js: 'text/javascript', json: 'application/json', svg: 'image/svg+xml', jpg: 'image/jpeg', webp: 'image/webp', woff2: 'font/woff2' };

let folder = '';
test.beforeAll(() => {
  folder = mkdtempSync('/tmp/everytest-looks-');
  execFileSync('node', [join(ROOT, 'site/build.mjs')], { env: { ...process.env, SITE_OUT: folder } });
});
test.afterAll(() => {
  rmSync(folder, { recursive: true });
});

async function open(page: Page, path: string) {
  await page.goto('about:blank');
  await page.unrouteAll();
  await page.route('**/*', route => {
    const { hostname, pathname } = new URL(route.request().url());
    if (hostname !== 'site.test') return route.abort();
    const file = join(folder, pathname.endsWith('/') ? `${pathname}index.html` : pathname);
    return route.fulfill({ body: readFileSync(file), contentType: TYPES[file.split('.').pop() as 'html'] });
  });
  await page.goto(`http://site.test/${path}`);
}

const PATHS = ['', ...(FEATURES.compare ? ['compare/'] : []), 'docs/', ...PAGES.slice(1).map(page => `docs/${page}/`), 'plugins/', ...CATALOG.map(({ id }: { id: string }) => `plugins/${id}/`)];

everywhere('the site', PATHS, open);
