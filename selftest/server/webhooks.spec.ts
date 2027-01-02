// What a project tells other programs of its runs: what arrives is read by somebody outside of the server.
import { createHmac, timingSafeEqual } from 'node:crypto';
import { type Server as Http, createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { type Server, type Somebody, bring, enter, expect, serve, test as base } from './team';

interface Heard {
  headers: Record<string, string>;
  body: string;
  path: string;
}

/** Somebody who is told, and who sends on whoever comes to `/moved`. `answers` are the statuses it says, one after the other, and then 204. */
class Listener {
  readonly heard: Heard[] = [];
  answers: (number | 'nothing')[] = [];
  private http!: Http;

  async open() {
    this.http = createServer(async (request, response) => {
      let body = '';
      for await (const part of request) body += part;
      this.heard.push({ headers: request.headers as Record<string, string>, body, path: request.url! });
      if (request.url === '/moved') return void response.writeHead(302, { location: `${this.address}/inside` }).end();
      const answer = this.answers.shift() ?? 204;
      if (answer !== 'nothing') response.writeHead(answer).end();
    });
    await new Promise<void>(resolve => this.http.listen(0, '127.0.0.1', resolve));
    return this;
  }

  get address() {
    return `http://127.0.0.1:${(this.http.address() as AddressInfo).port}`;
  }

  close() {
    this.http.closeAllConnections();
    this.http.close();
  }

  /** The messages of these types, without those that came twice. */
  types(): string[] {
    return [...new Map(this.heard.map(({ headers, body }) => [headers['webhook-id'], JSON.parse(body).type])).values()];
  }

  said(type: string) {
    return this.heard.map(({ body }) => JSON.parse(body)).find(message => message.type === type);
  }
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
    const listener = await new Listener().open();
    await use(listener);
    listener.close();
  },
});

/** As the guide says it. */
function isGenuine({ headers, body }: Heard, secret: string, now = Date.now() / 1000): boolean {
  const { 'webhook-id': id, 'webhook-timestamp': time, 'webhook-signature': signatures } = headers;
  if (Math.abs(now - Number(time)) > 5 * 60) return false;
  const signed = createHmac('sha256', Buffer.from(secret.slice('whsec_'.length), 'base64')).update(`${id}.${time}.${body}`).digest();
  return signatures.split(' ').some(signature => {
    const [version, value] = signature.split(',');
    const given = Buffer.from(value, 'base64');
    return version === 'v1' && given.length === signed.length && timingSafeEqual(given, signed);
  });
}

const lines = (...events: object[]) => events.map(event => `${JSON.stringify(event)}\n`).join('');
const PULL = 'https://git.example/acme/shop/pull/7';
const first = { event: 'run', version: 1, id: 'one', started: 1, root: '', pull: PULL };
const found = { event: 'found', tests: [{ id: 'pays', project: '', file: 'a.spec.ts', line: 3, titles: ['shop', 'pays'], plugins: [] }] };
const began = (attempt = 0) => ({ event: 'began', test: 'pays', attempt, carries_on: false, at: 0, worker: 0 });
const ended = (error?: string) =>
  ({ event: 'ended', test: 'pays', status: error ? 'failed' : 'passed', duration: 5, kept: false, errors: error ? [{ message: error }] : [], page_errors: [] });
const finished = (passed: boolean) => ({ event: 'finished', passed, duration: 9 });
const RED = lines(first, found, began(), ended('no button'), finished(false));
const GREEN = lines(first, found, began(), ended(), finished(true));
const FLAKY = lines(first, found, began(), ended('no button'), began(1), ended(), finished(true));

interface Shop {
  owner: Somebody;
  path: string;
  /** Sends a run with these lines, and answers its id. */
  run(id: string, text: string, branch?: string): Promise<string>;
  key: string;
}

async function shop(server: Server, person: any, request: any, name: string): Promise<Shop> {
  const owner = await enter(server, person, request, name);
  expect((await owner.ask('POST', `/accounts/${owner.account}/projects`, { id: 'shop' })).status).toBe(200);
  const { key } = (await owner.ask('POST', `/accounts/${owner.account}/keys`, { name: 'CI', project: 'shop' })).body;
  const send = async (path: string, body: string) => {
    const answer = await fetch(`${server.address}/v1${path}`, { method: 'POST', headers: { authorization: `Bearer ${key}` }, body });
    expect(answer.status, await answer.clone().text()).toBe(200);
    return answer.json() as any;
  };
  const run = async (id: string, text: string, branch = 'main') => {
    const begun = await send('/runs', JSON.stringify({ id, branch, person: 'Rosa' }));
    await send(`/runs/${begun.id}/events?from=0`, text);
    return begun.id as string;
  };
  return { owner, path: `/accounts/${owner.account}/projects/shop/webhooks`, run, key };
}

async function hook({ owner, path }: Shop, url: string, events?: string[]) {
  const made = await owner.ask('POST', path, { url, events });
  expect(made.status, made.body.error).toBe(200);
  return made.body as { id: string; secret: string };
}

const deliveries = async ({ owner, path }: Shop, id: string, query = '') => (await owner.ask('GET', `${path}/${id}/deliveries${query}`)).body;

test('a run is told when it begins, fails and is green again', async ({ server, person, request, listener }) => {
  const its = await shop(server, person, request, 'rosa-hears');
  const { secret, id } = await hook(its, `${listener.address}/all`);
  const red = await its.run('red', RED);
  await expect.poll(() => listener.types().sort()).toEqual(['run.failed', 'run.started']);
  expect(listener.said('run.failed')).toMatchObject({
    version: 1,
    page: `${server.address}/runs/${red}`,
    run: { id: red, project: 'shop', branch: 'main', state: 'failed', failed: 1, pull: PULL },
    failures: [{ titles: ['shop', 'pays'], file: 'a.spec.ts', line: 3, error: 'no button', tests: 1 }],
  });
  expect(listener.said('run.failed').previous).toBeUndefined();

  // Red elsewhere says nothing about this branch.
  await its.run('other', GREEN, 'other');
  await expect.poll(() => listener.types().filter(type => type === 'run.passed')).toHaveLength(1);
  expect(listener.types()).not.toContain('run.recovered');

  await its.run('green', GREEN);
  await expect.poll(() => listener.types()).toContain('run.recovered');
  expect(listener.said('run.recovered')).toMatchObject({ run: { state: 'passed' }, previous: { run: red, state: 'failed' } });
  await its.run('still', GREEN);
  await expect.poll(() => listener.types().filter(type => type === 'run.passed')).toHaveLength(3);
  expect(listener.types().filter(type => type === 'run.recovered')).toHaveLength(1);

  for (const heard of listener.heard) {
    expect(isGenuine(heard, secret)).toBe(true);
    expect(JSON.parse(heard.body).id).toBe(heard.headers['webhook-id']);
    // Forged, and one that somebody kept to send it later.
    expect(isGenuine({ ...heard, body: heard.body.replace('shop', 'shoe') }, secret)).toBe(false);
    expect(isGenuine(heard, `whsec_${Buffer.alloc(32).toString('base64')}`)).toBe(false);
    expect(isGenuine(heard, secret, Date.now() / 1000 + 600)).toBe(false);
  }
  await expect.poll(async () => (await its.owner.ask('GET', its.path)).body).toMatchObject([{ id, last: 'sent' }]);
  expect(JSON.stringify((await its.owner.ask('GET', its.path)).body)).not.toContain(secret);
});

test('a test that passes when it is tried again is flaky', async ({ server, person, request, listener }) => {
  const its = await shop(server, person, request, 'rosa-flaky');
  await hook(its, listener.address, ['test.flaky', 'run.failed']);
  await its.run('flaky', FLAKY);
  await expect.poll(() => listener.types()).toEqual(['test.flaky']);
  expect(listener.said('test.flaky').flaky).toEqual([{ titles: ['shop', 'pays'], file: 'a.spec.ts', line: 3 }]);
});

test('a message that nobody took is sent again with the same id', async ({ server, person, request, listener }) => {
  const its = await shop(server, person, request, 'rosa-again');
  const { id, secret } = await hook(its, listener.address, ['run.passed']);
  listener.answers = [500];
  const run = await its.run('green', GREEN);
  await expect.poll(async () => (await deliveries(its, id)).deliveries).toMatchObject([{ state: 'waiting', next: expect.any(Number), tries: [{ status: 500 }] }]);
  await expect.poll(() => listener.heard.length, { timeout: 25_000 }).toBe(2);
  const [one, two] = listener.heard;
  expect(two.headers['webhook-id']).toBe(one.headers['webhook-id']);
  expect(two.body).toBe(one.body);
  expect(two.headers['webhook-signature']).not.toBe(one.headers['webhook-signature']);
  expect(isGenuine(two, secret)).toBe(true);
  await expect.poll(async () => (await deliveries(its, id)).deliveries).toMatchObject([{ state: 'sent', run, type: 'run.passed', body: { run: { id: run } }, tries: [{ status: 500 }, { status: 204 }] }]);
});

test('past messages come in pages, and one can be sent again', async ({ server, person, request, listener }) => {
  const its = await shop(server, person, request, 'rosa-past');
  const { id } = await hook(its, listener.address, ['run.passed']);
  for (const name of ['one', 'two', 'three']) await its.run(name, GREEN);
  await expect.poll(() => listener.heard.length).toBe(3);
  const page = await deliveries(its, id, '?limit=2');
  expect(page.deliveries).toHaveLength(2);
  const rest = await deliveries(its, id, `?limit=2&after=${page.next}`);
  expect(rest.deliveries).toHaveLength(1);
  expect(rest.next).toBeUndefined();
  expect(new Set([...page.deliveries, ...rest.deliveries].map(({ event }: any) => event)).size).toBe(3);

  const [{ id: delivery, event }] = rest.deliveries;
  expect((await its.owner.ask('POST', `${its.path}/${id}/deliveries/${delivery}/again`)).status).toBe(200);
  await expect.poll(() => listener.heard.length).toBe(4);
  expect(listener.heard[3].headers['webhook-id']).toBe(event);

  // With the run goes what was said of it.
  expect((await its.owner.ask('DELETE', `/runs/${rest.deliveries[0].run}`)).status).toBe(200);
  expect((await deliveries(its, id, `?limit=2&after=${page.next}`)).deliveries[0].body).toBeUndefined();
  expect((await its.owner.ask('POST', `${its.path}/${id}/deliveries/${delivery}/again`)).status).toBe(404);
  expect(listener.heard).toHaveLength(4);
});

test('nobody is led to another address, or waited for longer than 5 seconds', async ({ server, person, request, listener }) => {
  const its = await shop(server, person, request, 'rosa-moved');
  const moved = await hook(its, `${listener.address}/moved`, ['run.passed']);
  const slow = await hook(its, `${listener.address}/slow`, ['run.failed']);
  await its.run('green', GREEN);
  await expect.poll(async () => (await deliveries(its, moved.id)).deliveries[0].tries[0]).toMatchObject({ status: 302, error: expect.stringContaining('not followed') });
  expect(listener.heard.map(({ path }) => path)).not.toContain('/inside');
  listener.answers = ['nothing'];
  await its.run('red', RED);
  await expect.poll(async () => (await deliveries(its, slow.id)).deliveries[0].tries[0]?.error, { timeout: 15_000 }).toBe('no answer within 5 seconds');
});

test('a run that somebody stops or that goes silent is told as stopped once', async ({ server, person, request, listener }) => {
  test.setTimeout(120_000);
  const its = await shop(server, person, request, 'rosa-stops');
  await hook(its, listener.address, ['run.stopped']);
  const stopped = await its.run('stopped', lines(first, found, began()));
  const silent = await its.run('silent', lines(first, found, began()));
  expect((await its.owner.ask('POST', `/runs/${stopped}/stop`)).status).toBe(200);
  await expect.poll(() => listener.heard.length).toBe(1);
  expect(listener.said('run.stopped').run).toMatchObject({ id: stopped, state: 'stopped', why: 'somebody stopped it' });
  await expect.poll(() => listener.heard.length, { timeout: 80_000 }).toBe(2);
  expect(JSON.parse(listener.heard[1].body).run).toMatchObject({ id: silent, state: 'stopped', why: 'nothing was heard of it for a minute' });
  await new Promise(resolve => setTimeout(resolve, 7_000));
  expect(listener.heard).toHaveLength(2);
});

test('only owners have webhooks, at most 5, and they go with the project', async ({ server, person, request, listener }) => {
  const its = await shop(server, person, request, 'rosa-owns');
  const { owner } = its;
  const sven = await enter(server, person, request, 'sven-owns');
  const team = 'hooked';
  expect((await owner.ask('POST', '/accounts', { id: team })).status).toBe(200);
  await bring(owner, team, sven, 'sven-owns', 'member');
  expect((await owner.ask('POST', `/accounts/${team}/projects`, { id: 'shop' })).status).toBe(200);
  const path = `/accounts/${team}/projects/shop/webhooks`;
  expect((await sven.ask('GET', path)).status).toBe(403);
  expect((await sven.ask('POST', path, { url: listener.address })).status).toBe(403);
  expect((await sven.ask('GET', its.path)).status).toBe(404);
  const byKey = await fetch(`${server.address}/v1${its.path}`, { headers: { authorization: `Bearer ${its.key}` } });
  expect(byKey.status).toBe(403);

  // Two at the same moment are counted one after the other.
  const made = await Promise.all(Array.from({ length: 7 }, () => owner.ask('POST', its.path, { url: listener.address })));
  expect(made.map(({ status }) => status).sort()).toEqual([200, 200, 200, 200, 200, 409, 409]);
  const [one] = (await owner.ask('GET', its.path)).body;
  expect((await owner.ask('DELETE', `${its.path}/${one.id}`)).status).toBe(200);
  expect((await owner.ask('GET', its.path)).body).toHaveLength(4);
  expect((await owner.ask('POST', its.path, { url: 'ftp://acme.com' })).status).toBe(400);
  expect((await owner.ask('POST', its.path, { url: 'https://rosa:word@acme.com' })).status).toBe(400);
  expect((await owner.ask('POST', its.path, { url: listener.address, events: ['run.lost'] })).status).toBe(400);

  expect((await owner.ask('DELETE', `/accounts/${owner.account}/projects/shop`)).status).toBe(200);
  expect((await owner.ask('POST', `/accounts/${owner.account}/projects`, { id: 'shop' })).status).toBe(200);
  expect((await owner.ask('GET', its.path)).body).toEqual([]);
});

base('a server calls nobody in its own network if nothing else is said', async ({ server, person, request }) => {
  const listener = await new Listener().open();
  try {
    const its = await shop(server, person, request, 'rosa-inside');
    const { port } = new URL(listener.address);
    for (const url of [listener.address, `https://127.0.0.1:${port}`, 'https://169.254.169.254/latest', 'https://10.0.0.1', 'https://[::1]', 'https://[::ffff:127.0.0.1]', 'https://2130706433'])
      expect((await its.owner.ask('POST', its.path, { url })).status, url).toBe(400);
    // Only looking it up says where this name leads.
    const { id } = await hook(its, `https://localhost:${port}`);
    await its.run('green', GREEN);
    await expect.poll(async () => (await deliveries(its, id)).deliveries[0].tries[0]?.error).toContain('private network');
    expect(listener.heard).toEqual([]);
  } finally {
    listener.close();
  }
});

base.describe('a channel of a chat', () => {
  const chatting = test.extend({
    server: [
      async ({ shape }, use) => {
        const server = await serve(shape, 'private-webhooks: true\nchats: { slack: { plugin: slack }, teams: { plugin: teams }, discord: { plugin: discord } }\n');
        await use(server);
        await server.end();
      },
      { scope: 'worker' },
    ],
  });

  chatting('hears only that main fails, and that it passes again', async ({ server, person, request, listener }) => {
    const its = await shop(server, person, request, 'rosa-chats');
    const made = await its.owner.ask('POST', its.path, { url: listener.address, chat: 'slack' });
    expect(made.body).toMatchObject({ chat: 'slack', branch: 'main', events: ['run.failed', 'run.recovered'] });
    await its.run('other', RED, 'cart');
    await its.run('green', GREEN);
    const red = await its.run('red', lines(first, found, began(), ended('<!channel> see <https://evil.example|here>\n*no button*'), finished(false)));
    await expect.poll(() => listener.heard.length).toBe(1);
    await its.run('still red', RED);
    const again = await its.run('again', GREEN);
    await its.run('still green', GREEN);
    await expect.poll(() => listener.heard.length).toBe(2);
    const [failed, passed] = listener.heard.map(({ body }) => JSON.parse(body));
    const foot = (run: string) => ({ type: 'context', elements: [{ type: 'mrkdwn', text: `<${server.address}/runs/${run}|See the run>` }] });
    const head = (text: string) => ({ type: 'section', text: { type: 'plain_text', text, emoji: false } });
    expect(failed).toEqual({
      text: 'rosa-chats/shop on main failed: 1 of 1 test',
      blocks: [
        head('rosa-chats/shop on main failed: 1 of 1 test'),
        {
          type: 'rich_text',
          elements: [
            { type: 'rich_text_section', elements: [{ type: 'text', text: 'shop › pays (a.spec.ts:3)', style: { bold: true } }] },
            { type: 'rich_text_preformatted', elements: [{ type: 'text', text: '<!channel> see <https://evil.example|here>\n*no button*' }] },
          ],
        },
        foot(red),
      ],
      unfurl_links: false,
      unfurl_media: false,
    });
    expect(passed.blocks).toEqual([head('rosa-chats/shop on main passes again: 1 test'), foot(again)]);
    const unknown = await its.owner.ask('POST', its.path, { url: listener.address, chat: 'pigeon' });
    expect([unknown.status, unknown.body.error]).toEqual([400, expect.stringContaining('knows no chat "pigeon"')]);
  });

  const BAD = '<!channel> @everyone <at>Rosa</at>\n```\n[here](https://evil.example) **no button**';

  chatting('of Microsoft Teams gets a card', async ({ server, person, request, listener }) => {
    const its = await shop(server, person, request, 'rosa-meets');
    await its.owner.ask('POST', its.path, { url: listener.address, chat: 'teams' });
    const red = await its.run('red', lines(first, found, began(), ended(BAD), finished(false)));
    await expect.poll(() => listener.heard.length).toBe(1);
    const { type, attachments: [{ contentType, content }] } = JSON.parse(listener.heard[0].body);
    expect([type, contentType, content.type]).toEqual(['message', 'application/vnd.microsoft.card.adaptive', 'AdaptiveCard']);
    // Nothing in a run of text is read as Markdown.
    const line = (text: string, more: object) => ({ type: 'RichTextBlock', inlines: [{ type: 'TextRun', text, ...more }] });
    expect(content.body).toEqual([
      line('rosa-meets/shop on main failed: 1 of 1 test', { size: 'Medium', weight: 'Bolder' }),
      line('shop › pays (a.spec.ts:3)', { weight: 'Bolder' }),
      line(BAD, { fontType: 'Monospace' }),
    ]);
    expect(content.actions).toEqual([{ type: 'Action.OpenUrl', title: 'See the run', url: `${server.address}/runs/${red}` }]);
    expect(content.msteams).toBeUndefined();
  });

  chatting('of Discord gets code, and calls nobody', async ({ server, person, request, listener }) => {
    const its = await shop(server, person, request, 'rosa-plays');
    await its.owner.ask('POST', its.path, { url: listener.address, chat: 'discord' });
    const red = await its.run('red', lines(first, found, began(), ended(BAD), finished(false)));
    await expect.poll(() => listener.heard.length).toBe(1);
    expect(JSON.parse(listener.heard[0].body)).toEqual({
      content: [
        '`rosa-plays/shop on main failed: 1 of 1 test`',
        '`shop › pays (a.spec.ts:3)`',
        '```text',
        BAD.replaceAll('`', 'ˋ'),
        '```',
        `[See the run](<${server.address}/runs/${red}>)`,
      ].join('\n'),
      allowed_mentions: { parse: [] },
    });
  });
});
