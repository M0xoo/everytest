// The website builds, and every link of every page leads somewhere.
import { cpSync, existsSync, readFileSync, statSync, symlinkSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { expect, test as base } from '../project';

const ROOT = join(__dirname, '../..');
const TYPES = { html: 'text/html; charset=utf-8', css: 'text/css', js: 'text/javascript', json: 'application/json', svg: 'image/svg+xml' };

const test = base.extend<{ site: string }>({
  /** Builds a copy of the site and answers with its address. */
  site: async ({ project }, use) => {
    const modules = join(ROOT, 'site/node_modules');
    if (!existsSync(modules)) throw new Error('the site needs its packages: npm ci --ignore-scripts, in site/');
    const isSource = (file: string) => !/site\/(node_modules|dist)/.test(file);
    cpSync(join(ROOT, 'site'), project.at('site'), { recursive: true, filter: isSource });
    symlinkSync(modules, project.at('site/node_modules'));
    for (const file of ['bench/board.json', 'bench/board.mjs', 'container/compose.yml', 'install.ps1', 'install.sh', 'examples/order']) cpSync(join(ROOT, file), project.at(file), { recursive: true });
    const { said, exitCode } = await project.run(['node', 'site/build.mjs']);
    expect(said).toMatch(/^\d+ docs pages, \d+ plugins\n$/);
    expect(exitCode).toBe(0);

    const server = createServer((request, response) => {
      const { pathname } = new URL(request.url!, 'http://localhost');
      let file = project.at(`site/dist${pathname}`);
      if (existsSync(file) && statSync(file).isDirectory()) file = join(file, 'index.html');
      if (!existsSync(file)) return response.writeHead(404).end();
      response.writeHead(200, { 'content-type': TYPES[file.split('.').at(-1)!] ?? 'application/octet-stream' }).end(readFileSync(file));
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    await use(`http://127.0.0.1:${(server.address() as any).port}/`);
    server.close();
  },
});

test('it builds, and no link is dead', async ({ site, page }) => {
  const problems: string[] = [];
  let at = '';
  page.on('pageerror', (error) => problems.push(`${at}: ${error.message}`));
  // Whoever reads the site is known to nobody else.
  page.on('request', (request) => {
    if (/^http/.test(request.url()) && !request.url().startsWith(site)) problems.push(`${at}: it loads ${request.url()}`);
  });
  page.on('response', (response) => {
    if (response.status() >= 400) problems.push(`${at}: ${response.status()} for ${response.url()}`);
  });

  const targets = new Map<string, Set<string>>();
  const links: [from: string, to: string][] = [];
  const queue = [site];
  while (queue.length) {
    const address = queue.shift()!;
    if (targets.has(address)) continue;
    at = address.replace(site, '/');
    const response = await page.goto(address);
    const found = await page.evaluate(() => ({
      ids: [...document.querySelectorAll('[id]')].map(({ id }) => id),
      links: [...document.querySelectorAll('a[href]')].map((link) => (link as HTMLAnchorElement).href),
    }));
    targets.set(address, new Set(response!.ok() ? found.ids : undefined));
    for (const link of new Set(found.links)) {
      links.push([at, link]);
      const [target] = link.split('#');
      if (target.startsWith(site)) queue.push(target);
    }
  }
  for (const [from, to] of links) {
    const [target, id] = to.split('#');
    if (id && to.startsWith(site) && !targets.get(target)!.has(decodeURIComponent(id))) problems.push(`${from}: nothing is called #${id} in ${target}`);
    // Links to our own files are checked here, and nothing is asked of GitHub.
    const [, file] = target.match(/^https:\/\/github\.com\/M0xoo\/everytest\/(?:blob|tree)\/main\/(.*)$/) ?? [];
    if (file && !existsSync(join(ROOT, file))) problems.push(`${from}: there is no ${file} in the repository`);
  }
  expect(problems).toEqual([]);
  expect(targets.size).toBeGreaterThan(15);
});

test('the search finds every page', async ({ site, page, request }) => {
  const index = await (await request.get(`${site}search.json`)).json();
  expect(index.length).toBeGreaterThan(15);
  for (const { url } of index) expect((await request.get(site + url)).status(), url).toBe(200);
});
