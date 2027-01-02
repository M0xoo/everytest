// What a server keeps outlives its computer, an update and a mistake.
import { execFileSync } from 'node:child_process';
import { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { dynamo } from './aws';
import { disk, enter, ended, everytest, expect, onlyWithFile, SECRET, serve, started, test as base, type Server } from './team';

const test = base.extend<{ own: Server; act: (...given: string[]) => Promise<{ stdout: string; stderr: string; exitCode: number }> }>({
  own: async ({ shape }, use) => {
    const server = await serve(shape);
    await use(server);
    await server.end();
  },
  act: async ({ own, terminal }, use) => {
    await use((...given) => terminal.exec([everytest, 'server', ...given], { cwd: own.folder, env: own.env }));
  },
});

test.skip(({ shape }) => shape === 'calls', 'the storage is the same');

/** Changes what the file has, past the server. */
function change(file: string, sql: string) {
  execFileSync('node', ['-e', "new (require('node:sqlite').DatabaseSync)(process.argv[1], { timeout: 5000 }).exec(process.argv[2])", file, sql]);
}

test('a backup from a server that goes on brings everything back', async ({ own, act, person, request }) => {
  onlyWithFile(own.folder);
  const rosa = await enter(own, person, request, 'rosa');
  expect((await rosa.ask('POST', '/accounts', { id: 'acme' })).status).toBe(200);
  const copied = await act('backup', '--to', 'copy');
  expect(copied.exitCode, copied.stderr).toBe(0);
  expect((await rosa.ask('DELETE', '/accounts/acme')).status).toBe(200);

  const early = await act('restore', '--from', 'copy');
  expect(early.stderr).toContain('stop it first');
  await own.stop();
  const full = await act('restore', '--from', 'copy');
  expect(full.stderr).toContain('--replace');
  const back = await act('restore', '--from', 'copy', '--replace');
  expect(back.exitCode, back.stderr).toBe(0);
  await own.start();
  const { accounts } = (await rosa.ask('GET', '/me')).body;
  expect(accounts.map((account: { id: string }) => account.id).sort()).toEqual(['acme', 'rosa']);
});

test('a backup is all that another computer needs', async ({ own, act, person, request, terminal }, info) => {
  onlyWithFile(own.folder);
  const rosa = await enter(own, person, request, 'rosa');
  expect((await act('backup', '--to', 'copy')).exitCode).toBe(0);
  await own.stop();
  const other = info.outputPath('other');
  cpSync(join(own.folder, 'copy'), join(other, 'copy'), { recursive: true });
  const restored = await terminal.exec([everytest, 'server', 'restore', '--from', 'copy'], { cwd: other, env: { STAND_IN_SECRET: SECRET } });
  expect(restored.exitCode, restored.stderr).toBe(0);
  const server = await started([everytest, 'server'], other, { STAND_IN_SECRET: SECRET });
  const me = await request.get(`${server.address}/v1/me`, { headers: { authorization: `Bearer ${rosa.token}` } });
  expect((await me.json()).id).toBe(rosa.id);
  await ended(server.process);
});

test('refuses half a backup, and leaves what is there', async ({ own, act, person, request }) => {
  onlyWithFile(own.folder);
  const rosa = await enter(own, person, request, 'rosa');
  expect((await act('backup', '--to', 'copy')).exitCode).toBe(0);
  await own.stop();
  const entries = join(own.folder, 'copy/entries');
  writeFileSync(entries, readFileSync(entries).subarray(0, 5000));
  const damaged = await act('restore', '--from', 'copy', '--replace');
  expect(damaged.exitCode).toBe(1);
  expect(damaged.stderr).toContain('nothing was brought back');
  rmSync(join(own.folder, 'copy/about.json'));
  expect((await act('restore', '--from', 'copy', '--replace')).stderr).toContain('is no whole backup');
  await own.start();
  expect((await rosa.ask('GET', '/me')).body.id).toBe(rosa.id);
});

test('an update keeps a copy of what was there, and an older version refuses what is newer', async ({ own, act, person, request, terminal }) => {
  onlyWithFile(own.folder);
  const rosa = await enter(own, person, request, 'rosa');
  await own.stop();
  const file = join(own.folder, 'everytest.db');
  const by = (version: string, format: number) =>
    change(file, `UPDATE entries SET value = '{"format":${format},"by":"${version}"}' WHERE key = 'server/version'`);
  by('0.0.0', 1);
  await own.start();
  expect((await rosa.ask('GET', '/me')).body.id).toBe(rosa.id);
  expect(existsSync(join(own.folder, 'before-update/about.json'))).toBe(true);

  // Who starts the old version again keeps the only copy from before the update.
  const about = join(own.folder, 'before-update/about.json');
  const version = (await terminal.exec([everytest, '--version'])).stdout.trim().split(' ')[1];
  expect(JSON.parse(readFileSync(about, 'utf8'))).toEqual({ format: 1, by: '0.0.0' });
  await own.stop();
  writeFileSync(about, JSON.stringify({ format: 1, by: version }));
  by('99.0.0', 1);
  const { mtimeMs } = statSync(join(own.folder, 'before-update/entries'));
  await own.start();
  expect(statSync(join(own.folder, 'before-update/entries')).mtimeMs).toBe(mtimeMs);

  await own.stop();
  by('99.0.0', 2);
  await expect(own.start()).rejects.toThrow(/written by EveryTest 99\.0\.0, which is newer/);
  expect((await act('restore', '--from', 'before-update', '--replace')).exitCode).toBe(0);
  await own.start();
  expect((await rosa.ask('GET', '/me')).body.id).toBe(rosa.id);
});

test('an update without room for its copy says so, and the version from before goes on', async ({ shape, own, terminal }) => {
  test.skip(shape === 'aws', 'a table and a bucket have no disk that gets full');
  test.skip(process.platform === 'win32' || (process.platform === 'linux' && !process.env.CI), 'needs a disk of its own');
  await own.stop();
  const folder = join(own.folder, 'disk');
  const away = disk(folder);
  try {
    for (const name of readdirSync(own.folder).filter(name => /^(server\.yml|everytest\.db)/.test(name))) cpSync(join(own.folder, name), join(folder, name));
    const by = (version: string) =>
      change(join(folder, 'everytest.db'), `UPDATE entries SET value = '{"format":1,"by":"${version}"}' WHERE key = 'server/version'`);
    change(join(folder, 'everytest.db'), "INSERT INTO files (name, bytes) VALUES ('large', zeroblob(20000000))");
    by('0.0.0');
    // Leaves 10 MB.
    execFileSync('node', ['-e', `
      const { bavail, bsize } = fs.statfsSync(process.argv[1]);
      fs.writeFileSync(process.argv[1] + '/other', Buffer.alloc(bavail * bsize - (10 << 20), 1));
    `, folder]);
    const start = () => started([everytest, 'server'], folder, own.env);
    await expect(start()).rejects.toThrow('nothing was changed and the version from before still works: the disk of the server is full. Make room there');
    expect(existsSync(join(folder, 'before-update'))).toBe(false);

    by((await terminal.exec([everytest, '--version'])).stdout.trim().split(' ')[1]);
    const before = await start();
    await ended(before.process);
  } finally {
    away();
  }
});

test('an update needs no folder where the storage makes no backups', async ({ shape, own, act, person, request }) => {
  test.skip(shape !== 'aws', 'the storage makes backups');
  const rosa = await enter(own, person, request, 'rosa');
  const refused = await act('backup', '--to', 'copy');
  expect(refused.exitCode).toBe(1);
  expect(refused.stderr).toContain('the plugin aws makes no backups. Its own service has to');
  expect(existsSync(join(own.folder, 'copy'))).toBe(false);

  await own.stop();
  const [, table] = readFileSync(join(own.folder, 'server.yml'), 'utf8').match(/table: ([^,]+)/)!;
  const Key = { group: { S: 'server' }, name: { S: 'version' } };
  const written = async () => JSON.parse((await dynamo('GetItem', { TableName: table, Key, ConsistentRead: true })).Item.value.S).by;
  const now = await written();
  await dynamo('UpdateItem', {
    TableName: table,
    Key,
    UpdateExpression: 'SET #value = :value',
    ExpressionAttributeNames: { '#value': 'value' },
    ExpressionAttributeValues: { ':value': { S: '{"format":1,"by":"0.0.0"}' } },
  });
  chmodSync(own.folder, 0o555);
  try {
    await own.start();
  } finally {
    chmodSync(own.folder, 0o755);
  }
  expect(await written()).toBe(now);
  expect((await rosa.ask('GET', '/me')).body.id).toBe(rosa.id);
});

test('restore finds the copy of an update from anywhere, and says when a backup belongs to somebody else', async ({ shape, own, act, person, request, terminal }, info) => {
  test.skip(shape === 'aws', 'its own service makes the backups');
  const rosa = await enter(own, person, request, 'rosa');
  expect((await act('backup', '--to', 'before-update')).exitCode).toBe(0);
  await own.stop();
  const elsewhere = info.outputPath('elsewhere');
  mkdirSync(elsewhere, { recursive: true });
  const restore = () => terminal.exec([everytest, 'server', 'restore', join(own.folder, 'server.yml'), '--from', 'before-update', '--replace'], { cwd: elsewhere, env: own.env });
  if (process.platform !== 'win32') {
    const copy = join(own.folder, 'before-update');
    chmodSync(copy, 0o000);
    const closed = await restore();
    chmodSync(copy, 0o700);
    expect(closed.exitCode).not.toBe(0);
    expect(closed.stderr).toContain('belongs to somebody else');
  }
  const done = await restore();
  expect(done.exitCode, done.stderr).toBe(0);
  expect(readdirSync(elsewhere)).toEqual([]);
  await own.start();
  expect((await rosa.ask('GET', '/me')).body.id).toBe(rosa.id);
});

test('check says what works, and what does not', async ({ own, act }) => {
  const well = await act('check');
  expect(well.exitCode, well.stdout).toBe(0);
  for (const line of ['✓ server', '✓ address', '✓ storage', '✓ sign-in with stand-in', '✓ ci with stand-in', '✓ machines']) expect(well.stdout).toContain(line);

  const config = join(own.folder, 'server.yml');
  writeFileSync(config, `${readFileSync(config, 'utf8')}address: https://tests.invalid\n`);
  const lost = await act('check');
  expect(lost.exitCode).toBe(1);
  expect(lost.stdout).toMatch(/✗ address: cannot reach https:\/\/tests\.invalid.*correct `address` in server\.yml/);
  await own.stop();
  expect((await act('check')).stdout).toContain('✗ server: nothing listens');
});

test('check notices a client secret that the service refuses', async ({ own, terminal }) => {
  const { stdout, exitCode } = await terminal.exec([everytest, 'server', 'check'], { cwd: own.folder, env: { ...own.env, STAND_IN_SECRET: 'another' } });
  expect(exitCode).toBe(1);
  expect(stdout).toMatch(/✗ sign-in with stand-in: the client or its secret is wrong \(invalid_client.*It is `stand-in` in server\.yml/);
  expect(stdout).not.toContain('another');
});

test('check notices a CI service that cannot be reached, or is not known', async ({ own, act }) => {
  const config = join(own.folder, 'server.yml');
  const before = readFileSync(config, 'utf8');
  const ci = (what: string) => writeFileSync(config, before.replace(/^( {2}stand-in: \{ plugin: oidc, ).*$/m, `$1${what} }`));
  ci('issuer: "http://127.0.0.1:9", repository: repository, id: repository_id');
  const { stdout, exitCode } = await act('check');
  expect(exitCode).toBe(1);
  expect(stdout).toMatch(/✗ ci with stand-in: cannot reach http:\/\/127\.0\.0\.1:9\/\.well-known\/openid-configuration: .*refused.*It is `stand-in` below `ci` in server\.yml/i);
  ci('service: gitlub');
  expect((await act('check')).stdout).toMatch(/✗ ci with stand-in: .*gitlub/);
});
