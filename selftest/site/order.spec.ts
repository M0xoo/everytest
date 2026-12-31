// The order that the front page follows: its test runs, and sees when the shop leaves something out. So do its plugin
// example and the failure it shows.
import { join } from 'node:path';
import { expect, freePort, test, type Project } from '../project';
import { read, ROOT, steady } from './docs';

const LEFT_OUT = [
  ['the row', "('Ada', 36)", "('Ada', 35)", 'database.table'],
  ['the message', "state: 'placed'", "state: 'lost'", 'kafka.topic'],
  ['the mail', 'subject: `Your order', 'subject: `An order', 'mail.to'],
];

const shop = async (project: Project) => {
  project.copy(join(ROOT, 'examples/order'));
  expect((await project.run(['npm', 'ci', '--ignore-scripts', '--no-audit', '--no-fund'])).exitCode).toBe(0);
};

test('the order of the front page', async ({ project }) => {
  await shop(project);
  const { said, exitCode } = await project.check();
  expect(said).toMatch(/^ {2}1 passed/m);
  expect(exitCode).toBe(0);
});

for (const [what, from, to, named] of LEFT_OUT) {
  test(`the order of the front page, with ${what} wrong`, async ({ project }) => {
    await shop(project);
    project.edit('server.mjs', from, to);
    const line = 1 + project.read('order.spec.ts').split('\n').findIndex((text) => text.includes(named));
    const { said, exitCode } = await project.check();
    expect(said).toContain(`at order.spec.ts:${line}:`);
    expect(said).toMatch(/^ {2}1 failed/m);
    expect(exitCode).toBe(1);
  });
}

/** What a visitor reads in the block of the front page that has this in it. */
const shown = (part: string) => {
  const block = [...read('site/src/home.html').matchAll(/<pre[^>]*>([^]*?)<\/pre>/g)].find(([, html]) => html.includes(part))!;
  return block[1].replace(/<[^>]+>/g, '').replace(/&gt;/g, '>').replace(/&lt;/g, '<').replace(/&amp;/g, '&');
};

test('the order of the front page, in its plugin example', async ({ project }) => {
  project.write({
    'everytest.config.ts': `export default { use: { redisOptions: { server: 'redis:8' } } };`,
    'shop.ts': `import { createServer } from 'node:http';
import { connect } from 'node:net';
import { test as base, expect } from 'everytest';
export const test = base.extend({ baseURL: async ({ redis }, use) => {
  const { hostname, port, password, pathname } = new URL(await redis.address());
  const server = createServer((request, response) => {
    const orders = [\`AUTH \${password}\`, \`SELECT \${pathname.slice(1)}\`, 'SET order:1042 placed', ''].join('\\r\\n');
    if (request.url === '/order') connect(Number(port), hostname).resume().end(orders);
    response.setHeader('content-type', 'text/html').end('<button onclick="fetch(\\'/order\\')">Place order</button>');
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  await use(\`http://127.0.0.1:\${server.address().port}\`);
  server.closeAllConnections();
  server.close();
} });
export { expect };`,
    'a.spec.ts': `import { test, expect } from './shop';\n${shown('stores the order')}`,
  });
  const { said, exitCode } = await project.check();
  expect(said).toMatch(/^ {2}1 passed/m);
  expect(exitCode).toBe(0);
});

test('the order of the front page, as it fails there', async ({ project }) => {
  project.copy(join(ROOT, 'site/shots/shop'));
  const port = await freePort();
  project.edit('shop.mjs', 'listen(3000', `listen(${port}`);
  project.write({ 'everytest.config.ts': project.read('everytest.config.ts').replaceAll('3000', `${port}`) });
  const { said } = await project.check('checkout.spec.ts');
  const parts = steady(shown('Place your order')).split(/\n+…\n+|\n\n/);
  expect(parts.length).toBe(4);
  for (const part of parts) expect(steady(said)).toContain(part);
});
