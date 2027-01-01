// How much may run, and what it may cost: what a run gets that wants a machine, and what it is told if it gets none.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { type Server, type Somebody, enter, expect, onlyWithFile, serve, test as base } from './team';

const PLUGIN = JSON.stringify(join(__dirname, 'machines.mjs'));

const test = base.extend<{ limited: (limits: string, machines?: string) => Promise<Server> }>({
  limited: async ({ shape }, use) => {
    const servers: Awaited<ReturnType<typeof serve>>[] = [];
    await use(async (limits, machines = '') => {
      servers.push(await serve(shape, `machines: { plugin: ${PLUGIN}${machines} }\nlimits: { ${limits} }\n`));
      return servers.at(-1)!;
    });
    for (const server of servers) await server.end();
  },
});

/** A key for a project of this account, which is made if it is not there. */
async function keyFor(somebody: Somebody, account: string, project = 'shop', minutes?: number): Promise<string> {
  await somebody.ask('POST', `/accounts/${account}/projects`, { id: project });
  const made = await somebody.ask('POST', `/accounts/${account}/keys`, { name: 'CI', project, minutes });
  expect(made.status, made.body.error).toBe(200);
  return made.body.key;
}

async function send(server: Server, key: string, path: string, body = '') {
  const answer = await fetch(`${server.address}/v1${path}`, { method: 'POST', headers: { authorization: `Bearer ${key}` }, body });
  return { status: answer.status, body: (await answer.json()) as any };
}

const lines = (...events: object[]) => events.map(event => `${JSON.stringify(event)}\n`).join('');
const FINISHED = lines({ event: 'finished', passed: true, duration: 9 });

/** A run that wants a machine, as the command asks for one. */
class Run {
  server: Server;
  key: string;
  id: string;

  constructor(server: Server, key: string, id: string) {
    this.server = server;
    this.key = key;
    this.id = id;
  }

  static async begin(server: Server, key: string, name: string, machines = 1, wants = {}): Promise<Run> {
    const begun = await send(server, key, '/runs', JSON.stringify({ id: name, person: 'Rosa', machines, wants }));
    expect(begun.status, begun.body.error).toBe(200);
    return new Run(server, key, begun.body.id);
  }

  /** Says that it is still there, and hears how it is. */
  async state(): Promise<{ state: string; why?: string }> {
    return (await send(this.server, this.key, `/runs/${this.id}/events?from=0`)).body;
  }

  async is(state: string, why = '', timeout = 15_000) {
    await expect.poll(() => this.state(), { timeout }).toMatchObject({ state, ...(why ? { why: expect.stringContaining(why) } : {}) });
  }

  async finish() {
    const told = await send(this.server, this.key, `/runs/${this.id}/events?from=0`, FINISHED);
    expect(told.status, told.body.error).toBe(200);
    // It is kept for whoever fetches what the tests left there.
    expect((await send(this.server, this.key, `/runs/${this.id}/stop`)).status).toBe(200);
    await expect.poll(() => log(this.server)).toContain(`stop ${this.id}-1`);
  }
}

/** What the machines were told, seen from outside of the server. */
const log = (server: Server) => {
  const file = join(server.folder, 'machines.log');
  return existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n') : [];
};
const starts = (server: Server) => log(server).filter(line => line.startsWith('start'));

/** Makes this month the last one in all that a server keeps, as if it was midnight before the first. The server has to be stopped. */
function nextMonth(server: Server): { last: string; now: string } {
  onlyWithFile(server.folder);
  const [now, last] = [0, -1].map(more => {
    const today = new Date();
    return new Date(Date.UTC(today.getUTCFullYear(), today.getUTCMonth() + more, 1)).toISOString().slice(0, 7);
  });
  const change = `const { DatabaseSync } = require('node:sqlite');
    const [file, now, last] = process.argv.slice(1);
    new DatabaseSync(file, { timeout: 5000 }).prepare("UPDATE entries SET key = replace(key, ?1, ?2), value = replace(value, ?1, ?2) WHERE key LIKE 'spent/%' OR key LIKE 'minutes/%'").run(now, last);`;
  execFileSync('node', ['-e', change, join(server.folder, 'everytest.db'), now, last]);
  return { last, now };
}

/** What the store has under a name that begins like this, read past the server. */
function kept(server: Server, prefix: string): any[] {
  onlyWithFile(server.folder);
  const read = `const { DatabaseSync } = require('node:sqlite');
    const [file, prefix] = process.argv.slice(1);
    console.log(JSON.stringify(new DatabaseSync(file, { readOnly: true, timeout: 5000 }).prepare("SELECT value FROM entries WHERE key LIKE ? || '%'").all(prefix).map(row => JSON.parse(row.value))));`;
  return JSON.parse(execFileSync('node', ['-e', read, join(server.folder, 'everytest.db'), prefix], { encoding: 'utf8' }));
}

const usage = async (somebody: Somebody, account: string) => (await somebody.ask('GET', `/accounts/${account}/usage`)).body;

test('a run gets a machine, and its minutes are counted once it has given it back', async ({ limited, person, request }) => {
  const server = await limited('minutes: 200, start-minutes: 50, runs: 2, longest: 10');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  const run = await Run.begin(server, key, 'a');
  await run.is('running');
  await expect.poll(() => log(server)).toEqual([`start ${run.id}-1 10`]);
  expect(await usage(rosa, 'rosa')).toMatchObject({ used: 0, of: 200, by: [], limits: { runs: 2, minutes: 10, processors: 2, memory: 4 } });
  await run.finish();
  expect(log(server)).toEqual([`start ${run.id}-1 10`, `stop ${run.id}-1`]);
  await expect.poll(async () => (await usage(rosa, 'rosa')).used).toBe(1);
  const { by, renews } = await usage(rosa, 'rosa');
  expect(by).toEqual([{ name: 'Rosa', kind: 'person', projects: { shop: 1 } }]);
  const now = new Date();
  expect(renews).toBe(Date.UTC(now.getUTCFullYear(), now.getUTCMonth() + 1, 1));
  expect((await rosa.ask('GET', '/me')).body.accounts).toMatchObject([{ id: 'rosa', used: 1, of: 200 }]);
  expect((await rosa.ask('GET', '/accounts/rosa/keys')).body).toMatchObject([{ used: 1 }]);
  expect((await rosa.ask('GET', `/runs/${run.id}`)).body).toMatchObject({ state: 'passed' });
  // It is over, and so is what it may send.
  expect((await send(server, key, `/runs/${run.id}/events?from=1`, FINISHED)).status).toBe(409);
});

test('runs that come at once share the last minutes, and none gets one twice', async ({ limited, person, request }) => {
  const server = await limited('minutes: 3, longest: 2');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  const runs = await Promise.all(['a', 'b', 'c', 'd'].map(name => Run.begin(server, key, name)));
  const states = async () => Promise.all(runs.map(async run => (await run.state()).state));
  await expect.poll(async () => (await states()).sort()).toEqual(['running', 'running', 'waiting', 'waiting']);
  await expect.poll(() => log(server).map(line => line.split(' ')[2]).sort()).toEqual(['1', '2']);
  const waiting = [];
  for (const run of runs) if ((await run.state()).state === 'waiting') waiting.push(run);
  for (const run of waiting) await run.is('waiting', 'set aside');

  // One minute of the two comes back, and one of those that wait gets it.
  const longer = log(server).find(line => line.endsWith(' 2'))!.split(' ')[1];
  await runs.find(({ id }) => `${id}-1` === longer)!.finish();
  await expect.poll(async () => (await states()).sort()).toEqual(['passed', 'running', 'running', 'waiting']);
  for (const run of runs) if ((await run.state()).state === 'running') await run.finish();
  await expect.poll(async () => (await states()).sort()).toEqual(['passed', 'passed', 'passed', 'refused']);
  const refused = [];
  for (const run of runs) if ((await run.state()).state === 'refused') refused.push(run);
  await refused[0].is('refused', 'rosa has used 3 of 3 minutes this month. They start again on 1 ');
  expect((await rosa.ask('GET', `/runs/${refused[0].id}`)).body).toMatchObject({ state: 'refused', why: expect.stringContaining('--on') });
  expect(await usage(rosa, 'rosa')).toMatchObject({ used: 3, of: 3 });
  expect(starts(server)).toHaveLength(3);
});

test('a run ends when the minutes do, and one that is silent ends too', async ({ limited, person, request }) => {
  test.setTimeout(150_000);
  const server = await limited('minutes: 3, longest: 10');
  const rosa = await enter(server, person, request, 'rosa');
  const short = await Run.begin(server, await keyFor(rosa, 'rosa', 'shop', 1), 'a');
  const silent = await Run.begin(server, await keyFor(rosa, 'rosa'), 'b');
  await short.is('running');
  await expect.poll(() => log(server).length).toBe(2);
  expect(log(server)).toEqual([`start ${short.id}-1 1`, `start ${silent.id}-1 2`]);
  // Nobody asks for the second one from here on, as if its command was killed.
  await short.is('stopped', 'after the 1 min that were left', 80_000);
  expect(log(server)).toContain(`stop ${short.id}-1`);
  expect((await send(server, short.key, `/runs/${short.id}/events?from=0`, FINISHED)).status).toBe(409);
  await expect.poll(() => log(server), { timeout: 30_000 }).toContain(`stop ${silent.id}-1`);
  await expect.poll(async () => (await rosa.ask('GET', `/runs/${silent.id}`)).body).toMatchObject({ state: 'stopped', why: expect.stringContaining('nothing was heard') });
});

test('whoever came first goes first, and an account that waits for itself holds nobody up', async ({ limited, person, request }) => {
  const server = await limited('runs: 1, machines: 2');
  const [rosa, ben, cleo] = [await enter(server, person, request, 'rosa'), await enter(server, person, request, 'ben'), await enter(server, person, request, 'cleo')];
  const key = await keyFor(rosa, 'rosa');
  const first = await Run.begin(server, key, 'a');
  await first.is('running');
  const second = await Run.begin(server, key, 'b');
  await second.is('waiting', 'as many machines as it may have at once');
  const other = await Run.begin(server, await keyFor(ben, 'ben'), 'a');
  await other.is('running');
  const last = await Run.begin(server, await keyFor(cleo, 'cleo'), 'a');
  await last.is('waiting', 'all machines are busy');
  await first.finish();
  await second.is('running');
  await last.is('waiting', 'all machines are busy');
  await other.finish();
  await last.is('running');
  expect((await usage(rosa, 'rosa')).of).toBeUndefined();
});

test('a run gets its machine at once, however often its command asks', async ({ shape, limited, person, request }) => {
  const server = await limited('machines: 1');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  let before = await Run.begin(server, key, 'first');
  await before.is('running');
  for (const name of ['a', 'b', 'c']) {
    const next = await Run.begin(server, key, name);
    let state = 'waiting';
    let seen = 0;
    const asking = Array.from({ length: 8 }, async () => {
      while (state === 'waiting') state = (await next.state()).state;
      seen ||= Date.now();
    });
    await next.is('waiting', 'all machines are busy');
    const free = Date.now();
    await before.finish();
    await Promise.all(asking);
    expect(state).toBe('running');
    // The server looks by itself once a second. Where each request starts one, that alone may take as long.
    if (shape === 'server') expect(seen - free).toBeLessThan(900);
    before = next;
  }
});

test('the budget is never passed, and whoever looks after the server hears at 80 and at 100 %', async ({ limited, person, request }) => {
  const told: string[] = [];
  const listener = createServer(async (request, response) => {
    let body = '';
    for await (const part of request) body += part;
    told.push(JSON.parse(body).text);
    response.end();
  });
  await new Promise<void>(resolve => listener.listen(0, '127.0.0.1', resolve));
  const { port } = listener.address() as { port: number };
  const server = await limited(`budget: 10, longest: 1, tell: "http://127.0.0.1:${port}/"`, ', start: 3, minute: 1');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  const [a, b] = [await Run.begin(server, key, 'a'), await Run.begin(server, key, 'b')];
  await a.is('running');
  await b.is('running');
  const c = await Run.begin(server, key, 'c');
  await c.is('waiting', "month's budget is set aside");
  expect(told).toEqual([]);
  await a.finish();
  await c.is('waiting');
  expect(told).toEqual([]);
  await b.finish();
  await c.is('refused', 'this server has used its budget for ');
  await expect.poll(() => told.length).toBe(2);
  for (const part of ['80 % of the $10', '100 % of the $10']) expect(told.filter(text => text.includes(`: ${part}`)), part).toHaveLength(1);
  await (await Run.begin(server, key, 'd')).is('refused', 'budget');
  expect(told).toHaveLength(2);
  expect(starts(server)).toHaveLength(2);
  await new Promise(resolve => listener.close(resolve));
});

test('what is exactly at a limit still runs, and nothing after it', async ({ limited, person, request }) => {
  const minutes = await limited('minutes: 2, longest: 1');
  const budget = await limited('budget: 8, longest: 1', ', start: 3, minute: 1');
  for (const [server, why] of [[minutes, 'has used 2 of 2 minutes'], [budget, 'has used its budget']] as const) {
    const rosa = await enter(server, person, request, 'rosa');
    const key = await keyFor(rosa, 'rosa');
    for (const name of ['a', 'b']) {
      const run = await Run.begin(server, key, name);
      await run.is('running');
      await run.finish();
    }
    await (await Run.begin(server, key, 'c')).is('refused', why);
    expect(starts(server)).toHaveLength(2);
    expect(await usage(rosa, 'rosa')).toMatchObject({ used: 2 });
  }
});

test('short runs count their seconds, not a minute each', async ({ limited, person, request }) => {
  const server = await limited('minutes: 3, longest: 1', ', least: 0');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  for (const name of ['a', 'b', 'c']) {
    const run = await Run.begin(server, key, name, 2);
    await run.is('running');
    await run.finish();
    await expect.poll(() => Object.keys(kept(server, 'spent/')[0].going)).toEqual([]);
  }
  // Six machines were on, each for a moment.
  expect(starts(server)).toHaveLength(6);
  expect(await usage(rosa, 'rosa')).toMatchObject({ used: 1, of: 3 });
});

test('runs of different people that come at the same moment do not pass the budget or the number of machines', async ({ limited, person, request }) => {
  const budget = await limited('budget: 8, longest: 1', ', start: 3, minute: 1');
  const machines = await limited('machines: 2');
  for (const server of [budget, machines]) {
    const keys = [];
    for (const name of ['rosa', 'ben', 'cleo', 'dan']) keys.push(await keyFor(await enter(server, person, request, name), name));
    const runs = await Promise.all(keys.map(key => Run.begin(server, key, 'a')));
    const states = async () => (await Promise.all(runs.map(async run => (await run.state()).state))).sort();
    await expect.poll(states).toEqual(['running', 'running', 'waiting', 'waiting']);
    // Some rounds later it is still so.
    await new Promise(resolve => setTimeout(resolve, 2500));
    expect(await states()).toEqual(['running', 'running', 'waiting', 'waiting']);
    expect(starts(server)).toHaveLength(2);
  }
});

test('the budget holds when the server is started again, and nobody hears of it twice', async ({ limited, person, request }) => {
  const server = await limited('budget: 8, longest: 1', ', start: 3, minute: 1');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  const [a, b] = [await Run.begin(server, key, 'a'), await Run.begin(server, key, 'b')];
  await a.is('running');
  await b.is('running');
  // What is set aside for runs that go on is still set aside.
  await server.stop();
  await server.start();
  const c = await Run.begin(server, key, 'c');
  await c.is('waiting', "month's budget is set aside");
  await a.finish();
  await b.finish();
  await c.is('refused', 'budget');
  await expect.poll(() => kept(server, 'spent/')).toMatchObject([{ cost: 8_000_000, told: 100, going: {} }]);
  await server.stop();
  await server.start();
  await (await Run.begin(server, key, 'd')).is('refused', 'budget');
  expect(starts(server)).toHaveLength(2);
  expect(kept(server, 'spent/')).toMatchObject([{ cost: 8_000_000, told: 100, going: {} }]);
});

test('at midnight before the first the minutes and the budget start again, and a run that goes on counts where it began', async ({ limited, person, request }) => {
  const server = await limited('minutes: 2, longest: 1, runs: 1, budget: 8', ', start: 3, minute: 1');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  const first = await Run.begin(server, key, 'a');
  await first.is('running');
  await first.finish();
  const over = await Run.begin(server, key, 'b');
  await over.is('running');
  const next = await Run.begin(server, key, 'c');
  await next.is('waiting');

  await server.stop();
  const { last, now } = nextMonth(server);
  await server.start();
  expect(await usage(rosa, 'rosa')).toMatchObject({ used: 0, of: 2, by: [] });
  // The one that began last month still goes on, and is the only one that may.
  await over.is('running');
  await next.is('waiting', 'as many machines as it may have at once');
  await over.finish();
  await next.is('running');
  await next.finish();
  await expect.poll(() => usage(rosa, 'rosa')).toMatchObject({ used: 1 });
  expect(kept(server, `spent/${last}`)).toMatchObject([{ cost: 8_000_000, going: {} }]);
  expect(kept(server, `spent/${now}`)).toMatchObject([{ cost: 4_000_000, going: {} }]);
  expect(starts(server)).toHaveLength(3);
});

test('what a machine really cost is counted, if that is known', async ({ limited, person, request }) => {
  const server = await limited('budget: 10, longest: 1', ', start: 6, minute: 0, cost: 1');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  // At the most that each can cost, the second one would be too much.
  for (const name of ['a', 'b', 'c']) {
    const run = await Run.begin(server, key, name);
    await run.is('running');
    await run.finish();
  }
});

test('somebody who is new gets less, and whoever loses their old account gets no new run at once', async ({ limited, person, request }) => {
  const server = await limited('minutes: 5, start-minutes: 1, longest: 1');
  expect((await (await fetch(`${server.address}/v1`)).json() as any).minutes).toEqual({ proven: 5, start: 1 });
  const came = (name: string, at: Date) => fetch(`${server.service}/came?person=${name}&at=${at.toISOString()}`);
  const day = 24 * 60 * 60 * 1000;
  await came('nia', new Date(Date.now() - 28 * day));
  const nia = await enter(server, person, request, 'nia');
  const key = await keyFor(nia, 'nia');
  const run = await Run.begin(server, key, 'a');
  await run.is('running');
  await run.finish();
  await (await Run.begin(server, key, 'b')).is('refused', 'With an account at The stand-in that is at least 30 days old, or 30 days after you first came here, it is 5 minutes');

  await came('nia', new Date(Date.now() - 32 * day));
  await enter(server, person, request, 'nia');
  const again = await Run.begin(server, key, 'c');
  await again.is('running');
  await again.finish();
  const going = await Run.begin(server, key, 'd');
  await going.is('running');
  // It has used 2, and 1 is all that somebody new has.
  await came('nia', new Date());
  await enter(server, person, request, 'nia');
  await (await Run.begin(server, key, 'e')).is('refused', 'nia has used 2 of 1 minutes');
  await going.is('running');
  await going.finish();
  expect((await nia.ask('GET', `/runs/${going.id}`)).body).toMatchObject({ state: 'passed' });
});

test('a key and a project have limits of their own, and a team that is made again has no new minutes', async ({ limited, person, request }) => {
  const server = await limited('minutes: 3, longest: 1');
  const rosa = await enter(server, person, request, 'rosa');
  expect((await rosa.ask('POST', '/accounts', { id: 'mill' })).status).toBe(200);
  const small = await keyFor(rosa, 'mill', 'shop', 1);
  const pass = async (key: string, name: string) => {
    const run = await Run.begin(server, key, name);
    await run.is('running');
    await run.finish();
  };
  await pass(small, 'a');
  await (await Run.begin(server, small, 'b')).is('refused', 'this key has used 1 of 1 minutes');
  expect((await rosa.ask('PATCH', '/accounts/mill/projects/shop', { minutes: 1 })).status).toBe(200);
  await (await Run.begin(server, await keyFor(rosa, 'mill'), 'c')).is('refused', 'the project shop has used 1 of 1 minutes');
  await pass(await keyFor(rosa, 'mill', 'blog'), 'd');

  const going = await Run.begin(server, await keyFor(rosa, 'mill', 'blog'), 'e');
  await going.is('running');
  expect((await rosa.ask('DELETE', '/accounts/mill')).status).toBe(200);
  await expect.poll(() => log(server)).toContain(`stop ${going.id}-1`);
  expect((await rosa.ask('POST', '/accounts', { id: 'mill-2' })).status).toBe(200);
  await expect.poll(() => usage(rosa, 'mill-2')).toMatchObject({ used: 3, of: 3, by: [] });
  await (await Run.begin(server, await keyFor(rosa, 'mill-2'), 'f')).is('refused', 'mill-2 has used 3 of 3');
  // Their own account is another thing.
  expect(await usage(rosa, 'rosa')).toMatchObject({ used: 0 });
});

test('no machine is left on, and one that does not start costs no minutes', async ({ limited, person, request }) => {
  const server = await limited('minutes: 5');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  writeFileSync(join(server.folder, 'broken'), '');
  await (await Run.begin(server, key, 'a')).is('refused', 'no machine could be started');
  rmSync(join(server.folder, 'broken'));
  const run = await Run.begin(server, key, 'b');
  await run.is('running');
  await expect.poll(() => log(server)).toEqual([`start ${run.id}-1 5`]);

  await server.stop();
  const [owner] = readdirSync(join(server.folder, 'on'));
  writeFileSync(join(server.folder, 'on', owner, 'lost'), '');
  await server.start();
  // A clock outside may have had it look a moment ago.
  await expect.poll(() => log(server), { timeout: 20_000 }).toContain('stop lost');
  await run.is('running');
  await run.finish();
  await expect.poll(() => usage(rosa, 'rosa')).toMatchObject({ used: 1 });
});

test('who signs in where nobody says since when they are there is new for 30 days', async ({ shape, limited, person, request }) => {
  test.skip(shape === 'aws', 'it changes the file of SQLite');
  const server = await limited('minutes: 5, start-minutes: 1, longest: 1');
  await fetch(`${server.service}/came?person=gil`);
  const gil = await enter(server, person, request, 'gil');
  const of = async () => (await usage(gil, 'gil')).of;
  expect(await of()).toBe(1);
  const change = `const { DatabaseSync } = require('node:sqlite');
    const store = new DatabaseSync(process.argv[1]);
    store.exec("PRAGMA busy_timeout = 5000; UPDATE entries SET value = json_set(value, '$.since', json_extract(value, '$.since') - 31 * 86400) WHERE key LIKE 'person/%'");`;
  execFileSync('node', ['-e', change, join(server.folder, 'everytest.db')]);
  expect(await of()).toBe(5);
});

test('a run gets several machines, and each counts for itself', async ({ limited, person, request }) => {
  const server = await limited('minutes: 200, runs: 3, longest: 10');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  const two = await Run.begin(server, key, 'a', 2);
  await two.is('running');
  expect(starts(server).sort()).toEqual([1, 2].map(number => `start ${two.id}-${number} 10`));
  const next = await Run.begin(server, key, 'b', 2);
  await next.is('waiting', 'as many machines as it may have at once, which is 3');
  await two.finish();
  await expect.poll(() => log(server)).toContain(`stop ${two.id}-2`);
  await next.is('running');
  await expect.poll(async () => (await usage(rosa, 'rosa')).used).toBe(2);
  await next.finish();
  const many = await Run.begin(server, key, 'c', 9);
  await many.is('running', 'it has 3 of the 9 machines it wanted: rosa may have 3 at once');
  expect(starts(server)).toHaveLength(7);
});

test('several machines share the last minutes and the rest of the budget', async ({ limited, person, request }) => {
  const minutes = await limited('minutes: 5, longest: 10');
  const rosa = await enter(minutes, person, request, 'rosa');
  const run = await Run.begin(minutes, await keyFor(rosa, 'rosa'), 'a', 2);
  await run.is('running');
  expect(starts(minutes).map(line => line.split(' ')[2])).toEqual(['2.5', '2.5']);
  const few = await limited('minutes: 2, longest: 10');
  const ben = await enter(few, person, request, 'ben');
  await (await Run.begin(few, await keyFor(ben, 'ben'), 'a', 4)).is('running', 'it has 2 of the 4 machines it wanted: only 2 min were left');
  const poor = await limited('budget: 8, longest: 1', ', start: 3, minute: 1');
  const cleo = await enter(poor, person, request, 'cleo');
  await (await Run.begin(poor, await keyFor(cleo, 'cleo'), 'a', 3)).is('running', 'it has 2 of the 3 machines it wanted: the budget');
});

test('a wish that cannot be met is refused, and never something else given', async ({ limited, person, request }) => {
  const server = await limited('longest: 5');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  await (await Run.begin(server, key, 'a', 1, { region: 'north' })).is('running');
  await (await Run.begin(server, key, 'b', 2, { region: 'south' })).is('refused', 'there is no such machine. The plugin machines says: there is no region south');
  await (await Run.begin(server, key, 'c', 1, { system: 'macos' })).is('refused', 'nobody can choose the system here');
  const unknown = await send(server, key, '/runs', JSON.stringify({ id: 'd', machines: 1, wants: { colour: 'red' } }));
  expect(unknown).toMatchObject({ status: 400, body: { error: expect.stringContaining('colour') } });
  expect(starts(server)).toHaveLength(1);
});

test('a wish that cannot be met costs nothing', async ({ limited, person, request }) => {
  const server = await limited('budget: 10, longest: 1', ', start: 6, minute: 0');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  for (const name of ['a', 'b']) await (await Run.begin(server, key, name, 1, { region: 'south' })).is('refused', 'there is no region south');
  await (await Run.begin(server, key, 'c')).is('running');
});

test('nobody can ask for more machines than anybody needs', async ({ limited, person, request }) => {
  const server = await limited('budget: 10, longest: 1', ', start: 1, minute: 1');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa');
  const asked = await send(server, key, '/runs', JSON.stringify({ id: 'a', machines: 4_000_000_000 }));
  expect(asked).toMatchObject({ status: 400, body: { error: 'a run can have 100 machines, not 4000000000' } });
  await (await Run.begin(server, key, 'b', 100)).is('running', 'it has 5 of the 100 machines it wanted');
});

test('a run that the rest of the budget is too little for gets less time', async ({ limited, person, request }) => {
  const server = await limited('budget: 5, longest: 60', ', start: 1, minute: 1');
  const rosa = await enter(server, person, request, 'rosa');
  const run = await Run.begin(server, await keyFor(rosa, 'rosa'), 'a');
  await run.is('running');
  expect(starts(server)).toEqual([`start ${run.id}-1 4`]);
});

test('a machine costs until it is given back, and its account only until the tests ended', async ({ limited, person, request }) => {
  const server = await limited('budget: 100, longest: 1, minutes: 5', ', start: 0, minute: 60, least: 0');
  const rosa = await enter(server, person, request, 'rosa');
  const run = await Run.begin(server, await keyFor(rosa, 'rosa'), 'a');
  await run.is('running');
  expect((await send(server, run.key, `/runs/${run.id}/events?from=0`, FINISHED)).status).toBe(200);
  await new Promise(resolve => setTimeout(resolve, 5000));
  expect((await send(server, run.key, `/runs/${run.id}/stop`)).status).toBe(200);
  await expect.poll(() => kept(server, 'spent/')[0].going).toEqual({});
  expect(kept(server, 'spent/')[0].cost).toBeGreaterThanOrEqual(5_000_000);
  expect(kept(server, 'minutes/')[0].seconds).toBeLessThan(5);
});

test('a machine that needs a while to start is soon asked for again, and is one', async ({ limited, person, request }) => {
  const server = await limited('minutes: 5', ', slow: true');
  const rosa = await enter(server, person, request, 'rosa');
  const run = await Run.begin(server, await keyFor(rosa, 'rosa'), 'a');
  const since = Date.now();
  const isOn = async () => (await send(server, run.key, `/runs/${run.id}/reach`)).body.is_on;
  await expect.poll(isOn, { timeout: 15_000, intervals: [50] }).toBe(true);
  // Its run waits for it.
  expect(Date.now() - since).toBeLessThan(1500);
  expect(starts(server)).toHaveLength(1);
  await run.finish();
});

test('two servers that share a place for machines do not end those of each other', async ({ limited, person, request }) => {
  const one = await limited('minutes: 5');
  const two = await limited('minutes: 5', `, place: ${JSON.stringify(one.folder)}`);
  const run = await Run.begin(one, await keyFor(await enter(one, person, request, 'rosa'), 'rosa'), 'a');
  const other = await Run.begin(two, await keyFor(await enter(two, person, request, 'ben'), 'ben'), 'a');
  await other.is('running');
  // Each looks for what it lost when it starts.
  for (const server of [one, two]) {
    await server.stop();
    await server.start();
  }
  await new Promise(resolve => setTimeout(resolve, 2500));
  expect(log(one)).toEqual([run, other].map(({ id }) => `start ${id}-1 5`));
});

test('what a server began that is gone since goes on with another one', async ({ limited, person, request }) => {
  test.setTimeout(150_000);
  const server = await limited('minutes: 5');
  const key = await keyFor(await enter(server, person, request, 'rosa'), 'rosa');
  const twin = await server.twin();
  writeFileSync(join(server.folder, 'stuck'), '');
  const asked = send({ ...server, address: twin.address }, key, '/runs', JSON.stringify({ id: 'a', person: 'Rosa', machines: 1 })).catch(() => {});
  await expect.poll(() => existsSync(join(server.folder, 'was-stuck'))).toBe(true);
  twin.process.kill('SIGKILL');
  await asked;
  const run = await Run.begin(server, key, 'a');
  expect(starts(server)).toEqual([]);
  const alive = async () => ((await run.state()).state === 'running' ? starts(server) : []);
  await expect.poll(alive, { timeout: 90_000 }).toEqual([`start ${run.id}-1 5`]);
  await run.finish();
});

test('a server without machines says so, and one with a wrong limit does not start', async ({ server, limited, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-plain');
  const key = await keyFor(rosa, 'rosa-plain');
  const asked = await send(server, key, '/runs', JSON.stringify({ id: 'a', machines: 1 }));
  expect(asked).toMatchObject({ status: 400, body: { error: expect.stringContaining('machines') } });
  const plain = await usage(rosa, 'rosa-plain');
  expect([plain.used, plain.of, plain.limits]).toEqual([0, undefined, undefined]);
  for (const wrong of ['longest: 0', 'runs: 0', 'minuts: 3', 'tell: "http://example.com/"']) await expect(limited(wrong), wrong).rejects.toThrow(wrong.split(':')[0]);
});

test('a run that is deleted still counts for its project and its key', async ({ limited, person, request }) => {
  const server = await limited('minutes: 5, longest: 1');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa', 'shop', 1);
  const run = await Run.begin(server, key, 'a');
  await run.is('running');
  expect((await rosa.ask('DELETE', `/runs/${run.id}`)).status).toBe(200);
  await expect.poll(() => log(server)).toContain(`stop ${run.id}-1`);
  await expect.poll(() => usage(rosa, 'rosa')).toMatchObject({ used: 1, by: [{ projects: { shop: 1 } }] });
  await (await Run.begin(server, key, 'b')).is('refused', 'this key has used 1 of 1 minutes');
});

test('a key reads so often in a minute, and hears how often it still can', async ({ limited, person, request }) => {
  const server = await limited('requests: 3');
  const rosa = await enter(server, person, request, 'rosa');
  const [key, other] = [await keyFor(rosa, 'rosa'), await keyFor(rosa, 'rosa')];
  const ask = async (by: string, path = '/accounts/rosa/runs') => {
    const answer = await fetch(`${server.address}/v1${path}`, { headers: { authorization: `Bearer ${by}` } });
    const said = (name: string) => answer.headers.get(name);
    return { status: answer.status, left: said('ratelimit-remaining'), next: said('ratelimit-reset'), later: said('retry-after'), body: (await answer.json()) as any };
  };
  // All of it has to be in the same minute.
  await expect.poll(() => new Date().getUTCSeconds(), { timeout: 30_000 }).toBeLessThan(40);
  expect(await ask(key)).toMatchObject({ status: 200, left: '2', later: null });
  // Nobody gets more by asking at the same time. What is not there counts too.
  const many = await Promise.all(Array.from({ length: 5 }, () => ask(key, '/runs/r_none')));
  expect(many.map(({ status }) => status).sort()).toEqual([404, 404, 429, 429, 429]);
  expect(many.filter(({ status }) => status === 404).map(({ left }) => left).sort()).toEqual(['0', '1']);
  const over = await ask(key);
  expect(over).toMatchObject({ status: 429, left: '0', later: over.next, body: { error: expect.stringContaining('3 times in a minute') } });

  // What tests tell is never held up.
  for (const id of ['a', 'b', 'c', 'd']) expect((await send(server, key, '/runs', JSON.stringify({ id }))).status).toBe(200);
  expect(await ask(other)).toMatchObject({ status: 200, left: '2' });
  const { status, body } = await rosa.ask('GET', '/accounts/rosa/runs');
  expect([status, body.runs.length]).toEqual([200, 4]);
});

test('whoever plays the clock does not make the server ask for its machines each time', async () => {
  const server = await serve('server', `machines: { plugin: ${PLUGIN} }\nclock: outside\n`);
  try {
    for (let times = 0; times < 5; times++) expect((await fetch(`${server.address}/v1/clock`, { method: 'POST' })).status).toBe(200);
    expect(readFileSync(join(server.folder, 'looks.log'), 'utf8')).toBe('look\n');
  } finally {
    await server.end();
  }
});

test('an answer names the plugin that refuses a machine, but not why one cannot be reached, and nowhere a secret', async ({ limited, person, request }) => {
  const server = await limited('longest: 1', ', token: { secret: STAND_IN_SECRET }');
  const key = await keyFor(await enter(server, person, request, 'rosa'), 'rosa');
  const run = await Run.begin(server, key, 'a');
  await run.is('running');
  writeFileSync(join(server.folder, 'cut-off'), '');
  const refused = await send(server, key, `/runs/${run.id}/shells`, JSON.stringify({ command: 'true' }));
  expect(refused).toEqual({ status: 503, body: { error: 'the machine cannot be reached, and the log of the server says why' } });
  rmSync(join(server.folder, 'on'), { recursive: true });
  const gone = await send(server, key, `/runs/${run.id}/shells`, JSON.stringify({ command: 'true' }));
  expect(gone).toEqual({ status: 400, body: { error: 'the plugin machines says: there is no such machine' } });
});
