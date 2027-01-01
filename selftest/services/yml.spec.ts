// All services that everytest.yml has a word for, in one run, with the servers they stand for.
import { spawn } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { everytest, expect, test } from '../project';
import { containers, gone, has } from './shared';

const YML = `sandbox:
  services:
    pg: { postgres: 18-alpine, setup: schema.sql }
    my: { mysql: 9, setup: my.sql }
    cache: { redis: 8-alpine }
    papers: { mongodb: 8 }
    post: { rabbitmq: 4 }
    log: { kafka: 3.9.1 }
    files: s3
  env:
    PG: "{pg.url}"
    MY: "{my.url}"
    CACHE: "{cache.url}"
    PAPERS: "{papers.url}"
    POST: "{post.url}"
    POST_OFFICE: "{post.management}"
    LOG: "{log.url}"
    FILES: "{files.url}"
    WORDS: "{pg.password} {my.password} {files.password}"
`;

const SPEC = `import { test, expect } from 'everytest';
for (const name of ['PG', 'MY']) test.describe(name, () => {
  test.use({ databaseOptions: { url: process.env[name] } });
  test('has its table', async ({ database }) => {
    await database.insert('things', { name: 'mine' });
    await expect(database.table('things')).toHaveRows([{ id: 1, name: 'mine' }]);
  });
});
test.describe('the others', () => {
  test.use({
    redisOptions: { url: process.env.CACHE }, mongodbOptions: { url: process.env.PAPERS }, kafkaOptions: { url: process.env.LOG },
    s3Options: { url: process.env.FILES },
  });
  test('redis', async ({ redis }) => { await redis.set('a', 'b'); await expect(redis.key('a')).toHaveValue('b'); });
  test('mongodb', async ({ mongodb }) => { await mongodb.insert('things', { name: 'mine' }); await expect(mongodb.find('things')).toHaveCount(1); });
  test('kafka', async ({ kafka }) => { await kafka.send('things', { name: 'mine' }); await expect(kafka.topic('things')).toContainMessage({ name: 'mine' }); });
  test('s3', async ({ s3 }) => { await s3.put('things/a.json', { name: 'mine' }); await expect(s3.object('things/a.json')).toHaveValue({ name: 'mine' }); });
});
test.describe('with its management', () => {
  test.use({ rabbitmqOptions: { server: process.env.POST, management: process.env.POST_OFFICE } });
  test('a test publishes', async ({ rabbitmq }) => { await rabbitmq.declare('things'); await rabbitmq.publish('things', { name: 'mine' }); await expect(rabbitmq.published('things')).toContainMessage({ name: 'mine' }); });
});
test('rabbitmq', async ({ terminal }) => {
  const { username, password, port, pathname } = new URL(process.env.POST!);
  const id = (await terminal.exec(['docker', 'ps', '-q', '--filter', 'publish=' + port])).stdout.trim();
  expect((await terminal.exec(['docker', 'exec', id, 'rabbitmqctl', 'authenticate_user', username, password])).stdout).toContain('Success');
  const permissions = await terminal.exec(['docker', 'exec', id, 'rabbitmqctl', '-q', 'list_permissions', '-p', decodeURIComponent(pathname.slice(1))]);
  expect(permissions.stdout).toContain(username);
});
test('words', () => console.log(process.env.WORDS));
`;

async function prepare(project) {
  test.skip(!(await has(project, 'docker')), 'needs Docker');
  mkdirSync(project.at('home'));
  project.write({
    'everytest.yml': YML,
    'schema.sql': 'CREATE TABLE things (id SERIAL PRIMARY KEY, name VARCHAR(20));',
    'my.sql': 'CREATE TABLE things (id INTEGER PRIMARY KEY AUTO_INCREMENT, name VARCHAR(20));',
    'a.spec.ts': SPEC,
  });
}

test.describe.configure({ mode: 'serial' });

test('every service has its server for one run, and none stays', async ({ project }) => {
  await prepare(project);
  const { said, exitCode } = await project.run([everytest, 'check'], { HOME: project.at('home') });
  expect(said).toContain('9 passed');
  expect(said).toContain('••• ••• •••');
  expect(exitCode).toBe(0);
  await gone(project, () => containers(project), 30_000);
});

for (const signal of ['SIGINT', 'SIGKILL'] as const) {
  test(`no server stays when the command gets ${signal}`, async ({ project }) => {
    await prepare(project);
    project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('waits', () => new Promise((done) => setTimeout(done, 60_000)));\n" });
    const env = Object.fromEntries(Object.entries({ ...process.env, ...project.env, HOME: project.at('home') }).filter(([, value]) => value != null));
    const running = spawn(everytest, ['check'], { cwd: project.directory, env: env as any, stdio: 'ignore' });
    const ended = new Promise((resolve) => running.on('exit', resolve));
    await expect.poll(async () => (await containers(project)).split('\n').length, { timeout: 60_000 }).toBe(7);
    running.kill(signal);
    await ended;
    await gone(project, () => containers(project), 30_000);
  });
}
