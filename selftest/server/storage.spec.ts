// What every plugin that keeps things for the server has to do, whatever is behind it.
import { spawn } from 'node:child_process';
import { mkdtempSync, mkdirSync } from 'node:fs';
import { createServer } from 'node:http';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { place } from './aws';
import { expect, test as base } from './team';

interface Entry { key: string; value: any; version: number }
interface Change { key: string; version?: number | null; value?: any; expires?: number }

class Plugin {
  child: ReturnType<typeof spawn>;
  waiting = new Map<number, (message: any) => void>();
  last = 0;
  session?: number;

  constructor(name: string, env: Record<string, string>) {
    this.child = spawn(join(dirname(process.env.EVERYTEST_UNDER_TEST!), `everytest-${name}`), [], { env: { ...process.env, ...env }, stdio: ['pipe', 'pipe', 'inherit'] });
    createInterface({ input: this.child.stdout! }).on('line', line => {
      // Versions can have more digits than a number here, and only have to come back as they were.
      const message = JSON.parse(line.replace(/"version":(\d+)/g, '"version":"$1"'));
      this.waiting.get(message.id)?.(message);
    });
  }

  async ask(method: string, more: object): Promise<any> {
    const id = ++this.last;
    const answer = new Promise<any>(resolve => this.waiting.set(id, resolve));
    this.child.stdin!.write(`${JSON.stringify({ id, method, session: this.session, ...more }).replace(/"version":"(\d+)"/g, '"version":$1')}\n`);
    const { result, error } = await answer;
    if (error) throw new Error(error.message);
    return result ?? null;
  }

  call = (action: string, params: object) => this.ask('call', { action, params });
  read = (key: string): Promise<Entry | null> => this.call('read', { key });
  list = (group: string, limit = 1000, after?: string): Promise<Entry[]> => this.call('list', { group, limit, after });
  write = (...changes: Change[]): Promise<boolean> => this.call('write', { changes: changes.map(change => ({ version: null, value: null, ...change })) });
}

const test = base.extend<{ open: (more?: { storage?: string }) => Promise<Plugin> }>({
  open: async ({ shape }, use) => {
    const open: Plugin[] = [];
    await use(async ({ storage } = {}) => {
      mkdirSync(join(__dirname, '.everytest/servers'), { recursive: true });
      const directory = mkdtempSync(join(__dirname, '.everytest/servers/storage-'));
      const at = shape === 'aws' ? await place() : undefined;
      const plugin = new Plugin(shape === 'aws' ? 'aws' : 'storage', at?.env ?? {});
      open.push(plugin);
      await plugin.ask('hello', { params: { protocol: 1 } });
      const options = at ? { table: at.name, endpoint: storage ?? new URL(process.env.SELFTEST_DYNAMODB!).origin } : { file: 'everytest.db' };
      plugin.session = (await plugin.ask('open', { params: { directory, options } })).session;
      return plugin;
    });
    for (const { child } of open) child.kill();
  },
});

test('a write does all of its changes or none', async ({ open }) => {
  const plugin = await open();
  expect(await plugin.write({ key: 'a/1', value: 'ü "x"' }, { key: 'b/1', value: { of: [1, null] } })).toBe(true);
  expect(await plugin.write({ key: 'c/1', value: 1 }, { key: 'a/1', value: 2 })).toBe(false);
  expect(await plugin.read('c/1')).toBeNull();
  const [a, b] = [(await plugin.read('a/1'))!, (await plugin.read('b/1'))!];
  expect([a.key, a.value, b.value]).toEqual(['a/1', 'ü "x"', { of: [1, null] }]);
  expect(await plugin.write({ key: 'a/1', version: a.version, value: 3 }, { key: 'b/1', version: b.version })).toBe(true);
  expect(await plugin.write({ key: 'a/1', version: a.version, value: 4 })).toBe(false);
  expect(await plugin.write({ key: 'b/1', version: b.version })).toBe(false);
  expect([(await plugin.read('a/1'))!.value, await plugin.read('b/1')]).toEqual([3, null]);
  expect(await plugin.write()).toBe(true);
});

test('one that was removed does not get its old version back', async ({ open }) => {
  const plugin = await open();
  await plugin.write({ key: 'a/1', value: 1 });
  const { version } = (await plugin.read('a/1'))!;
  expect(await plugin.write({ key: 'a/1', version })).toBe(true);
  expect(await plugin.write({ key: 'a/1', value: 1 })).toBe(true);
  expect(await plugin.write({ key: 'a/1', version, value: 2 })).toBe(false);
});

test('of many that write the same at once, one does', async ({ open }) => {
  const plugin = await open();
  for (const more of [[], [{ key: 'b/1', value: 1 }]]) {
    const done = await Promise.all(Array.from({ length: 12 }, (_, at) => plugin.write({ key: `a/${more.length}`, value: at }, ...more)));
    expect(done.filter(Boolean)).toHaveLength(1);
    expect((await plugin.read(`a/${more.length}`))!.value).toBe(done.indexOf(true));
  }
});

test('a group is listed whole, in the order of its bytes, and a part at a time', async ({ open }) => {
  const plugin = await open();
  const names = ['a', 'a%', 'b', 'ä', '😀', '\uffee'];
  await plugin.write(...names.map(name => ({ key: `run/x/${name}`, value: name })), { key: 'run/x', value: 0 }, { key: 'run/xy/a', value: 0 }, { key: 'run/x/a/b', value: 0 });
  const sorted = [...names].sort((one, other) => Buffer.compare(Buffer.from(one), Buffer.from(other)));
  expect((await plugin.list('run/x')).map(({ value }) => value)).toEqual(sorted);
  expect((await plugin.list('run/x', 2, 'a%')).map(({ value }) => value)).toEqual(['b', 'ä']);
  // More than DynamoDB answers at once, which is 1 MB.
  const large = Array.from({ length: 12 }, (_, at) => ({ key: `large/${String(at).padStart(3, '0')}`, value: String(at).padEnd(250_000, 'x') }));
  for (const change of large) expect(await plugin.write(change)).toBe(true);
  expect((await plugin.list('large')).map(({ key }) => key)).toEqual(large.map(({ key }) => key));
});

test('what is too old is gone, and its place is free', async ({ open }) => {
  const plugin = await open();
  const [past, soon] = [-5, 3600].map(more => Math.floor(Date.now() / 1000) + more);
  await plugin.write({ key: 'a/old', value: 1, expires: past }, { key: 'a/new', value: 1, expires: soon });
  expect(await plugin.read('a/old')).toBeNull();
  expect((await plugin.list('a', 1)).map(({ key }) => key)).toEqual(['a/new']);
  expect(await plugin.write({ key: 'a/old', value: 2 })).toBe(true);
  expect((await plugin.read('a/old'))!.value).toBe(2);
});

test('one write has 100 changes and no more', async ({ open }) => {
  const plugin = await open();
  const changes = Array.from({ length: 101 }, (_, at) => ({ key: `a/${at}`, value: at }));
  await expect(plugin.write(...changes)).rejects.toThrow('100 changes');
  expect(await plugin.write(...changes.slice(1))).toBe(true);
  expect(await plugin.list('a')).toHaveLength(100);
});

test('a write whose answer is lost was done once, and is said to be', async ({ shape, open }) => {
  test.skip(shape !== 'aws', 'there is no network between them');
  // Passes each request on, and drops the first answer to every write.
  const lost = new Set<string>();
  const between = createServer(async (from, to) => {
    const parts = [];
    for await (const part of from) parts.push(part);
    const body = Buffer.concat(parts);
    const { host, connection, 'content-length': _, ...headers } = from.headers as Record<string, string>;
    const answer = await fetch(process.env.SELFTEST_DYNAMODB!, { method: 'POST', headers, body });
    const said = Buffer.from(await answer.arrayBuffer());
    const isWrite = /PutItem|Transact/.test(headers['x-amz-target']);
    if (isWrite && !lost.has(String(body))) {
      lost.add(String(body));
      to.destroy();
    } else to.writeHead(answer.status, { 'content-type': 'application/x-amz-json-1.0' }).end(said);
  });
  await new Promise<void>(resolve => between.listen(0, '127.0.0.1', resolve));
  const { port } = between.address() as { port: number };
  const plugin = await open({ storage: `http://127.0.0.1:${port}` });
  expect(await plugin.write({ key: 'a/1', value: 1 })).toBe(true);
  const { version } = (await plugin.read('a/1'))!;
  expect(await plugin.write({ key: 'a/1', version, value: 2 }, { key: 'a/2', value: 2 })).toBe(true);
  // Somebody else's is not taken for one's own.
  expect(await plugin.write({ key: 'a/1', value: 3 })).toBe(false);
  expect(await plugin.write({ key: 'a/2', version: (await plugin.read('a/2'))!.version })).toBe(true);
  expect((await plugin.list('a')).map(({ value }) => value)).toEqual([2]);
  expect(lost.size).toBe(4);
  between.close();
});

test('files come back as they were, until they are dropped or too old', async ({ shape, open }) => {
  const plugin = await open();
  if (shape === 'aws') {
    const at = await place();
    plugin.session = (await plugin.ask('open', { params: { directory: '/', options: { bucket: at.name, endpoint: new URL(process.env.SELFTEST_S3!).origin } } })).session;
  }
  const keep = (name: string, bytes: Buffer, expires?: number) => plugin.call('keep', { name, bytes: bytes.toString('base64'), expires });
  const fetched = async (name: string) => {
    const bytes = await plugin.call('fetch', { name });
    return bytes === null ? null : Buffer.from(bytes, 'base64');
  };
  const large = Buffer.alloc(9 * 1024 * 1024, 'large');
  await keep('run/a/1 +&ü.png', Buffer.from('old'));
  await keep('run/a/1 +&ü.png', large);
  expect((await fetched('run/a/1 +&ü.png'))!.equals(large)).toBe(true);
  await keep('run/a/late', Buffer.from('late'), Math.floor(Date.now() / 1000) - 5);
  expect([await fetched('run/a/late'), await fetched('run/a/none')]).toEqual([null, null]);
  await keep('run/ab/1', Buffer.from('other'));
  // More than one list and one removal have.
  const many = Array.from({ length: 1005 }, (_, at) => `run/a/many/${at}<&>`);
  for (let at = 0; at < many.length; at += 50) await Promise.all(many.slice(at, at + 50).map(name => keep(name, Buffer.from('x'))));
  await plugin.call('drop', { prefix: 'run/a/' });
  expect([await fetched('run/a/1 +&ü.png'), await fetched(many[0]), await fetched(many[1004])]).toEqual([null, null, null]);
  expect(String(await fetched('run/ab/1'))).toBe('other');
});
