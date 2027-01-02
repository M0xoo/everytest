// Webhooks in the browser, on the real server: their secret, what arrives and what does not, and who sees them.
import { type Server as Http, createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { serve } from '../server/team';
import { looksGood, SCHEMES, SIZES } from './looks';
import { expect, makeProject, test as base, title } from './people';

interface Listener {
  address: string;
  heard: { type: string }[];
  /** The status of every answer from now on. */
  answer: number;
}

const test = base.extend<{ listener: Listener }>({
  // The listener is on this computer, where a server calls nobody if nothing else is said.
  server: [
    async ({ shape }, use) => {
      const server = await serve(shape, 'private-webhooks: true\n');
      await use(server);
      await server.end();
    },
    { scope: 'worker' },
  ],
  listener: async ({}, use) => {
    const http: Http = createServer(async (request, response) => {
      let body = '';
      for await (const part of request) body += part;
      listener.heard.push(JSON.parse(body));
      response.writeHead(listener.answer).end();
    });
    await new Promise<void>(resolve => http.listen(0, '127.0.0.1', resolve));
    const listener: Listener = { address: `http://127.0.0.1:${(http.address() as AddressInfo).port}/tests`, heard: [], answer: 204 };
    await use(listener);
    http.closeAllConnections();
    http.close();
  },
});

const RED = [
  { event: 'run', version: 1, id: 'one', started: 1, root: '' },
  { event: 'found', tests: [{ id: 'pays', project: '', file: 'shop.spec.ts', line: 3, titles: ['shop', 'pays'], plugins: [] }] },
  { event: 'began', test: 'pays', attempt: 0, carries_on: false, at: 0, worker: 0 },
  { event: 'ended', test: 'pays', status: 'failed', duration: 5, kept: false, errors: [{ message: 'no button' }], page_errors: [] },
  { event: 'finished', passed: false, duration: 9 },
];

/** Sends a run that fails, with a key of its own. */
const fail = (page, account: string, id = 'red') => page.evaluate(async ([account, id, lines]) => {
  const post = async (path: string, body: string, key?: string) => {
    const answer = await fetch(`/v1${path}`, { method: 'POST', headers: key ? { authorization: `Bearer ${key}` } : {}, body });
    if (!answer.ok) throw new Error(await answer.text());
    return answer.json();
  };
  const { key } = await post(`/accounts/${account}/keys`, JSON.stringify({ name: id, project: 'shop-web' }));
  const run = await post('/runs', JSON.stringify({ id, branch: 'checkout-words', person: 'Mara' }), key);
  await post(`/runs/${run.id}/events?from=0`, lines, key);
}, [account, id, RED.map(line => `${JSON.stringify(line)}\n`).join('')]);

async function makeWebhook(page, address: string): Promise<string> {
  await page.getByLabel('New webhook').fill(address);
  await page.getByRole('button', { name: 'Make the webhook' }).click();
  await expect(page.locator('.made')).toContainText('This is the secret of the webhook. Copy it now, it is shown once.');
  return (await page.locator('.made code').textContent())!;
}

/** Somebody with a project, on the page for its webhooks. */
async function owner(visit, server, name: string) {
  const page = await visit(name, `/${name}/keys`);
  await makeProject(page, 'shop-web');
  await page.getByRole('link', { name: 'Webhooks' }).click();
  await expect(title(page)).toHaveText('0 webhooks');
  return page;
}

test('a webhook shows its secret once, hears only what was chosen, and can be removed', async ({ visit, server, listener }) => {
  const page = await owner(visit, server, 'hooks-rosa');
  await expect(page.getByText('No address hears of the runs of shop-web yet.')).toBeVisible();
  for (const name of ['Run started', 'Run passed', 'Run stopped', 'Passed again', 'Flaky tests']) await page.getByLabel(name).uncheck();
  expect(await makeWebhook(page, listener.address)).toMatch(/^whsec_/);
  await expect(title(page)).toHaveText('1 webhook');
  await expect(page.locator('.table li')).toContainText(`${listener.address} Run failed`);
  await expect(page.locator('.table li')).toContainText('nothing sent yet');

  await fail(page, 'hooks-rosa');
  await expect.poll(() => listener.heard.map(({ type }) => type)).toEqual(['run.failed']);
  await page.reload();
  await expect(page.locator('.table li')).toContainText('last one arrived');
  expect(await page.content()).not.toContain('whsec_');

  await page.getByRole('button', { name: `Remove ${listener.address}` }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Remove' }).click();
  await expect(title(page)).toHaveText('0 webhooks');
  await expect(title(page)).toBeFocused();
});

test('a message that did not arrive says why, and can be sent again', async ({ visit, server, listener }) => {
  const page = await owner(visit, server, 'hooks-omar');
  await makeWebhook(page, listener.address);
  listener.answer = 500;
  await fail(page, 'hooks-omar');
  await page.getByRole('link', { name: listener.address }).click();
  const message = page.locator('.messages li').filter({ hasText: 'Run failed' });
  await expect(message).toContainText('Run 1, checkout-words');
  await expect(message).toContainText(/tried \d times?, again at \d\d:\d\d/);
  await message.locator('summary').click();
  await expect(message.locator('.facts')).toContainText('answered 500');
  await expect(message.locator('pre')).toContainText('"error": "no button"');

  listener.answer = 204;
  await message.getByRole('button', { name: 'Send again' }).click();
  // It stays open while the page hears what became of it.
  await expect(message.locator('.facts')).toContainText('answered 204');
  await expect(message.locator('.became')).toHaveText('arrived');
  await message.getByRole('link', { name: 'To the run' }).click();
  await expect(page).toHaveTitle('Run 1 · EveryTest');
});

test('older messages come when somebody asks for them, and new ones by themselves', async ({ visit, server, listener }) => {
  const page = await owner(visit, server, 'hooks-lena');
  await makeWebhook(page, listener.address);
  for (let at = 0; at < 11; at++) await fail(page, 'hooks-lena', `red-${at}`);
  await page.getByRole('link', { name: listener.address }).click();
  const messages = page.locator('.messages li');
  await expect(messages).toHaveCount(20);
  await page.getByRole('button', { name: 'Earlier messages' }).click();
  await expect(messages).toHaveCount(22);
  await expect(page.getByRole('button', { name: 'Earlier messages' })).toBeHidden();
  await fail(page, 'hooks-lena', 'newest');
  await expect(messages).toHaveCount(24);
  await expect(messages.first()).toContainText('Run 12');
});

test('what the server refuses is said, and only owners see webhooks', async ({ visit, server }) => {
  const page = await owner(visit, server, 'hooks-sara');
  await page.getByLabel('New webhook').fill('https://mara:secret@hooks.tinmug.example');
  await page.getByRole('button', { name: 'Make the webhook' }).click();
  await expect(page.getByRole('alert')).toContainText('no name or password in it');
  await page.goto(`${server.address}/hooks-sara/webhooks?project=shop-web&webhook=gone`);
  await expect(title(page)).toHaveText('There is no such page');

  const viewer = await visit('hooks-vera', '/hooks-vera/keys');
  await viewer.route('**/v1/me', async route => {
    const answer = await route.fetch();
    const me = await answer.json();
    me.accounts[0].role = 'member';
    await route.fulfill({ response: answer, json: me });
  });
  await viewer.reload();
  await expect(title(viewer)).toBeVisible();
  await expect(viewer.getByRole('link', { name: 'Webhooks' })).toHaveCount(0);
  await viewer.goto(`${server.address}/hooks-vera/webhooks`);
  await expect(title(viewer)).toHaveText('There is no such page');
});

test('the pages for webhooks fit every screen', async ({ visit, server, listener }) => {
  const page = await owner(visit, server, 'hooks-dora');
  const look = async (name: string) => {
    for (const [width, height] of SIZES) {
      for (const colorScheme of SCHEMES) {
        await page.setViewportSize({ width, height });
        await page.emulateMedia({ colorScheme });
        await looksGood(page, name);
      }
    }
  };
  await look('webhooks-none');
  await makeWebhook(page, `${listener.address}/${'donaudampfschifffahrt'.repeat(4)}`);
  await look('webhooks-made');
  // One that arrived, one that waits, and one that was tried too often, which takes more than a day.
  await fail(page, 'hooks-dora', 'first');
  await expect.poll(() => listener.heard.length).toBe(2);
  listener.answer = 500;
  await fail(page, 'hooks-dora', 'second');
  await expect.poll(() => listener.heard.length).toBeGreaterThan(3);
  await page.route(/\/v1\/.*\/(webhooks|deliveries)$/, async route => {
    const answer = await route.fetch();
    const said = await answer.json();
    const given = said.deliveries?.find(({ state, type }) => state === 'waiting' && type === 'run.failed');
    if (given) Object.assign(given, { state: 'failed', next: undefined, tries: Array(7).fill(given.tries[0]) });
    if (Array.isArray(said)) said[0].last = 'failed';
    await route.fulfill({ response: answer, json: said });
  });
  await page.reload();
  await expect(page.locator('.table li')).toContainText('last one failed');
  await look('webhooks');
  await page.locator('.table a').click();
  const failed = page.locator('.messages li').filter({ hasText: 'did not arrive, tried 7 times' });
  await failed.locator('summary').click();
  await expect(failed.locator('pre')).toBeVisible();
  await look('webhook-messages');
  // The page goes on asking until it is closed.
  await page.unrouteAll({ behavior: 'wait' });
});
