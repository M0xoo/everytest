// A service of everytest.yml that a plugin starts, here one that somebody else wrote.
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { everytest, expect, isRunning, test as base } from './shop';

/** A store of words on a port of its own, which takes a moment to close. */
const STORE = `import { createServer } from 'node:http'; import { appendFileSync } from 'node:fs'; import { createInterface } from 'node:readline';
const say = (message) => process.stdout.write(JSON.stringify(message) + '\\n');
const words = [];
const store = createServer(({ url, headers }, response) => {
  if (headers.authorization !== 'marked-word-0815') return response.writeHead(401).end();
  if (url !== '/') words.push(url.slice(1));
  response.end(words.join());
});
let options;
const methods = {
  hello: () => ({ name: 'store', version: '1.0.0', protocol: 1, kinds: [], options: [{ name: 'seen', description: 'A file' }, { name: 'broken', description: 'Whether it fails' }],
    actions: [['address', 'read'], ['office', 'read'], ['burn', 'act']].map(([name, kind]) => ({ name, description: name, kind })) }),
  open: async ({ params }) => {
    options = params.options;
    if (options.broken) throw new Error('the store has no shelves');
    await new Promise((done) => store.listen(0, '127.0.0.1', done));
    appendFileSync(options.seen, 'open ' + process.pid + '\\n');
    return 1;
  },
  call: ({ action }) => (action === 'office' ? 'http://chief:marked-office-0816@' : 'store://keeper:marked-word-0815@') + '127.0.0.1:' + store.address().port + '/words',
};
for await (const line of createInterface({ input: process.stdin })) {
  const request = JSON.parse(line);
  try { say({ id: request.id, result: (await methods[request.method]?.(request)) ?? null }); }
  catch (error) { say({ id: request.id, error: { code: 'invalid', message: error.message } }); }
}
await new Promise((done) => setTimeout(done, 500));
if (options) appendFileSync(options.seen, 'closed\\n');
process.exit();
`;

const SPEC = `import { test, expect } from 'everytest';
test('finds what the setup put there', async ({ request }) => {
  const { STORE_URL, STORE_HOST, STORE_PORT, STORE_USER, STORE_WORD, STORE_NAME } = process.env;
  expect(STORE_URL).toBe(\`store://\${STORE_USER}:\${STORE_WORD}@\${STORE_HOST}:\${STORE_PORT}/\${STORE_NAME}\`);
  const answer = await request.get(\`http://\${STORE_HOST}:\${STORE_PORT}/\`, { headers: { authorization: STORE_WORD } });
  expect(await answer.text()).toBe('chair');
  console.log('the word is', STORE_WORD);
});`;

const test = base.extend<{ asked: () => string[] }>({
  shop: async ({ shop, project }, use) => {
    shop.write({
      'store.mjs': STORE,
      'put.mjs': 'const [, , place, authorization] = process.argv; await fetch(`http://${place}`, { headers: { authorization } });',
      'a.spec.ts': SPEC,
      'everytest.yml': `sandbox:
  services:
    store: { plugin: ./store.mjs, seen: ${shop.seen}/asked }
  setup:
    run: node put.mjs {store.host}:{store.port}/chair {store.password}
    when: always
  env: { STORE_URL: "{store.url}", STORE_HOST: "{store.host}", STORE_PORT: "{store.port}", STORE_USER: "{store.user}", STORE_WORD: "{store.password}", STORE_NAME: "{store.name}" }
`,
    });
    shop.env.XDG_CONFIG_HOME = project.at('config');
    await use(shop);
  },
  asked: async ({ project }, use) => {
    await use(() => (project.has('seen/asked') ? project.read('seen/asked').trim().split('\n') : []));
  },
});

/** As if somebody had agreed to it in a terminal. */
function agree(project) {
  const checksums = [createHash('sha256').update(STORE).digest('hex')];
  project.write({ 'config/everytest/agreed.json': JSON.stringify({ checksums }) });
}

test('is there before the setup, new in every run, and ends with it', async ({ shop, project, asked }) => {
  agree(project);
  for (const run of [1, 2]) {
    const { said, exitCode } = await shop.check();
    expect(said).toContain('1 passed');
    expect(said).toContain('the word is •••');
    expect(said).not.toContain('marked-word-0815');
    expect(exitCode).toBe(0);
    expect(asked()).toHaveLength(2 * run);
    expect(asked().at(-1)).toBe('closed');
  }
});

test('says more than its address, and hides that password too', async ({ shop, project, asked }) => {
  agree(project);
  shop.edit('everytest.yml', 'env: {', 'env: { OFFICE: "{store.office}",');
  shop.edit('a.spec.ts', "  console.log('the word is', STORE_WORD);", "  expect(process.env.OFFICE).toBe(STORE_URL!.replace('store://keeper:marked-word-0815', 'http://chief:marked-office-' + '0816'));\n  console.log('the office is', process.env.OFFICE);");
  const { said } = await shop.check();
  expect(said).toContain('1 passed');
  expect(said).toContain('the office is http://chief:•••@127.0.0.1:');
  expect(said).not.toContain('marked-office-0816');
  // One that does not exist, and one that would do something.
  for (const name of ['offise', 'burn']) {
    shop.edit('everytest.yml', /\{store\.(office|offise)\}/.exec(project.read('shop/everytest.yml'))![0], `{store.${name}}`);
    const wrong = await shop.check();
    expect(wrong.said).toContain(`there is no \`{store.${name}}\`, as the plugin ./store.mjs has no action \`${name}\` that reads something`);
    expect(wrong.exitCode).toBe(1);
  }
  expect(asked()).toHaveLength(2);
});

test('ends when the test fails, and when it is not ready the reason is said', async ({ shop, project, asked }) => {
  agree(project);
  shop.edit('a.spec.ts', "toBe('chair')", "toBe('table')");
  expect((await shop.check()).said).toContain('1 failed');
  expect(asked().at(-1)).toBe('closed');
  shop.edit('everytest.yml', 'store.mjs,', 'store.mjs, broken: true,');
  const { said, exitCode } = await shop.check();
  expect(said).toContain('the service `store` did not start: the store has no shelves');
  expect(said).not.toContain('1 failed');
  expect(exitCode).toBe(1);
  expect(asked()).toHaveLength(2);
});

for (const signal of ['SIGINT', 'SIGKILL'] as const) {
  test(`does not stay when the command gets ${signal}`, async ({ shop, project, asked }) => {
    agree(project);
    shop.edit('a.spec.ts', '  const { STORE_URL', '  await new Promise((done) => setTimeout(done, 60_000));\n  const { STORE_URL');
    const env = Object.fromEntries(Object.entries({ ...process.env, ...project.env, ...shop.env }).filter(([, value]) => value != null));
    const running = spawn(everytest, ['check'], { cwd: shop.directory, env: env as any, stdio: 'ignore' });
    const ended = new Promise((resolve) => running.on('exit', resolve));
    await expect.poll(() => asked().length, { timeout: 30_000 }).toBe(1);
    const store = Number(asked()[0].slice(5));
    expect(isRunning(store)).toBe(true);
    running.kill(signal);
    await ended;
    await expect.poll(() => isRunning(store), { timeout: 20_000 }).toBe(false);
  });
}

test('a program of the project does not start before somebody agreed to it', async ({ shop, project, asked }) => {
  const { said, exitCode } = await shop.check();
  expect(said).toContain('names a program of its own');
  expect(exitCode).toBe(1);
  agree(project);
  expect((await shop.run(['check'], { CI: '1' })).said).toContain('CI runs only what is');
  expect(asked()).toEqual([]);
  await shop.check();
  expect((await shop.run(['check'], { CI: '1' })).said).toContain('1 passed');
});

test('is there, too, in a sandbox of somebody else that has the loopback of this computer', async ({ shop, project, asked }) => {
  const boxes = readFileSync(join(__dirname, 'boxes.mjs'), 'utf8');
  const checksums = [STORE, boxes].map((plugin) => createHash('sha256').update(plugin).digest('hex'));
  project.write({ 'config/everytest/agreed.json': JSON.stringify({ checksums }) });
  shop.write({ 'boxes.mjs': boxes });
  shop.edit('everytest.yml', 'sandbox:\n', `sandbox:\n  machine: { plugin: ./boxes.mjs, folder: ${shop.seen} }\n`);
  const { said } = await shop.check();
  expect(said).toContain('1 passed');
  expect(said).toContain('the word is •••');
  expect(said).not.toContain('marked-word-0815');
  expect(asked()).toHaveLength(2);
});
