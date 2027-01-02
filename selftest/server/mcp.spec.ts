// What a server tells coding agents over the Model Context Protocol.
import { type Server, type Somebody, enter, expect, test } from './team';

const lines = (...events: object[]) => events.map(event => `${JSON.stringify(event)}\n`).join('');
const began = { event: 'began', test: 'pays', attempt: 0, carries_on: false, at: 0, worker: 0 };
const found = { event: 'found', tests: [{ id: 'pays', project: '', file: 'a.spec.ts', line: 3, titles: ['shop', 'pays'], plugins: [] }] };
const request = (url: string, status: number | null, error?: string) =>
  ({ event: 'request', test: 'pays', start: 0, duration: 1, method: 'POST', url, kind: 'fetch', status, error });
const failed = (message: string) => lines(
  found, began,
  { event: 'step_began', test: 'pays', step: 1, parent: 0, title: 'click pay', kind: '', start: 0 },
  request('https://acme.com/fine', 200), request('https://acme.com/pay', 500), request('https://acme.com/away', null, 'connection refused'),
  { event: 'step_ended', test: 'pays', step: 1, duration: 1, error: message, kept: false },
  { event: 'ended', test: 'pays', status: 'failed', duration: 5, kept: false, errors: [{ message }], page_errors: ['TypeError: cart is undefined\n    at pay.js:3'] },
  { event: 'finished', passed: false, duration: 9 },
);

async function keyFor(somebody: Somebody, project: string): Promise<string> {
  await somebody.ask('POST', `/accounts/${somebody.account}/projects`, { id: project });
  return (await somebody.ask('POST', `/accounts/${somebody.account}/keys`, { name: 'CI', project })).body.key;
}

async function ran(server: Server, key: string, id: string, branch: string, text: string): Promise<string> {
  const send = async (path: string, body: string) =>
    (await fetch(`${server.address}/v1${path}`, { method: 'POST', headers: { authorization: `Bearer ${key}` }, body })).json() as any;
  const run = (await send('/runs', JSON.stringify({ id, branch }))).id;
  await send(`/runs/${run}/events?from=0`, text);
  return run;
}

/** Sends one message, as an agent does. */
async function tell(server: Server, token: string, message: unknown) {
  const headers = { authorization: `Bearer ${token}`, 'content-type': 'application/json', accept: 'application/json, text/event-stream' };
  const answer = await fetch(`${server.address}/v1/mcp`, { method: 'POST', headers, body: typeof message === 'string' ? message : JSON.stringify(message) });
  const text = await answer.text();
  return { status: answer.status, kind: answer.headers.get('content-type'), body: text ? JSON.parse(text) : undefined };
}

async function use(server: Server, token: string, name: string, given: object = {}) {
  const { body } = await tell(server, token, { jsonrpc: '2.0', id: 7, method: 'tools/call', params: { name, arguments: given } });
  const [{ type, text }] = body.result.content;
  expect(type).toBe('text');
  return { text, isError: body.result.isError };
}

test('an agent is greeted, hears of the tools, and of what it does wrong', async ({ server, person, request }) => {
  const key = await keyFor(await enter(server, person, request, 'rosa-greeted'), 'shop');
  const hello = (protocolVersion: string) =>
    ({ jsonrpc: '2.0', id: 'a', method: 'initialize', params: { protocolVersion, capabilities: {}, clientInfo: { name: 'x', version: '1' } } });
  const greeted = await tell(server, key, hello('2025-06-18'));
  expect(greeted).toMatchObject({ status: 200, kind: 'application/json', body: { jsonrpc: '2.0', id: 'a', result: { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'everytest-server' } } } });
  expect((await tell(server, key, hello('1999-01-01'))).body.result.protocolVersion).toBe('2025-11-25');
  expect(await tell(server, key, { jsonrpc: '2.0', method: 'notifications/initialized' })).toMatchObject({ status: 202, body: undefined });
  const { tools } = (await tell(server, key, { jsonrpc: '2.0', id: 0, method: 'tools/list' })).body.result;
  expect(tools.map(({ name }) => name)).toEqual(['list_runs', 'look_at_run']);
  for (const { inputSchema, annotations } of tools) expect([inputSchema.type, annotations.readOnlyHint]).toEqual(['object', true]);

  expect((await tell(server, key, { jsonrpc: '2.0', id: 1, method: 'resources/list' })).body).toMatchObject({ id: 1, error: { code: -32601 } });
  expect((await tell(server, key, { jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name: 'stop_run' } })).body).toMatchObject({ id: 2, error: { code: -32602 } });
  expect((await tell(server, key, 'hello')).body).toMatchObject({ id: null, error: { code: -32600 } });
  expect(await use(server, key, 'look_at_run', { id: 'r_1' })).toMatchObject({ isError: true, text: expect.stringContaining('run') });
  const headers = { authorization: `Bearer ${key}` };
  expect((await fetch(`${server.address}/v1/mcp`, { headers })).status).toBe(405);
  expect((await tell(server, 'everytest_key_wrong', hello('2025-06-18'))).status).toBe(401);
});

test('one answer has all that is needed to mend a failure, and whether main has it too', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-mends');
  const key = await keyFor(rosa, 'shop');
  const main = await ran(server, key, 'main', 'main', failed('no button "Pay"'));
  const same = await ran(server, key, 'same', 'cart', failed('no button "Pay"'));
  const { text, isError } = await use(server, key, 'look_at_run', { run: same });
  expect(isError).toBe(false);
  for (const said of ['shop › pays', 'a.spec.ts:3', 'step 1: click pay', 'no button "Pay"', 'TypeError: cart is undefined', 'POST https://acme.com/pay: 500',
    'POST https://acme.com/away: connection refused', `fails for the same reason on main: its newest run is ${main}`, 'everytest check a.spec.ts:3']) expect(text).toContain(said);
  expect(text).not.toContain('acme.com/fine');

  const other = await ran(server, key, 'other', 'cart', failed('the sum is wrong'));
  expect((await use(server, key, 'look_at_run', { run: `${server.address}/runs/${other}` })).text).toContain(`does not fail so on main: its newest run is ${main}`);
  expect((await use(server, key, 'look_at_run', { run: main })).text).not.toContain('newest run');

  const ids = async (token: string, given: object = {}) => JSON.parse((await use(server, token, 'list_runs', given)).text).runs.map(({ id }) => id);
  expect(await ids(key)).toEqual([other, same, main]);
  expect(await ids(key, { limit: 1 })).toEqual([other]);
  expect(await ids(rosa.token)).toEqual([other, same, main]);
});

test('a key that only reads is enough, and hears how often it still can', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-reads');
  await rosa.ask('POST', `/accounts/${rosa.account}/projects`, { id: 'shop' });
  const { key } = (await rosa.ask('POST', `/accounts/${rosa.account}/keys`, { name: 'agent', project: 'shop', reads: true })).body;
  const left = [];
  for (const id of [1, 2]) {
    const headers = { authorization: `Bearer ${key}` };
    const answer = await fetch(`${server.address}/v1/mcp`, { method: 'POST', headers, body: JSON.stringify({ jsonrpc: '2.0', id, method: 'ping' }) });
    expect([answer.status, await answer.json()]).toEqual([200, { jsonrpc: '2.0', id, result: {} }]);
    left.push(Number(answer.headers.get('ratelimit-remaining')));
  }
  // The minute may be over in between.
  expect([left[0] - 1, 599]).toContain(left[1]);
});

test('an agent sees what its key opens, and nothing else', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-apart');
  const [shop, blog] = [await keyFor(rosa, 'shop'), await keyFor(rosa, 'blog')];
  const run = await ran(server, blog, 'one', 'main', failed('a secret of the blog'));
  const jon = await enter(server, person, request, 'jon-apart');
  for (const token of [shop, jon.token]) {
    const { text, isError } = await use(server, token, 'look_at_run', { run });
    expect([isError, text]).toEqual([true, expect.not.stringContaining('secret of the blog')]);
    expect((await use(server, token, 'list_runs', { account: rosa.account, project: 'blog' })).isError).toBe(true);
  }
  const ids = async () => JSON.parse((await use(server, shop, 'list_runs')).text).runs.map(({ id }) => id);
  expect(await ids()).toEqual([]);
  const own = await ran(server, shop, 'two', 'main', failed('no button "Pay"'));
  expect(await ids()).toEqual([own]);
});
