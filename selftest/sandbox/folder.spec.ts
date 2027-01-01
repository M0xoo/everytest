// Runs in a folder of their own on this computer.
import { execFileSync, spawn } from 'node:child_process';
import { chmodSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { everytest, expect, freePort, isRunning, test } from './shop';

function filesIn(folder: string): string[] {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    return entry.isDirectory() ? filesIn(path) : entry.isFile() ? [path] : [];
  });
}

const read = (path: string) =>
  path.endsWith('.zip') ? execFileSync('unzip', ['-p', path], { maxBuffer: 1 << 28 }).toString() : readFileSync(path, 'latin1');

test('starts the app, runs there, and brings back what tests left', async ({ shop, project }) => {
  const { said, exitCode } = await shop.check();
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
  expect(project.read('shop/left.txt')).toBe('from the test');
  expect(project.has('shop/orders')).toBe(false);
  expect(shop.servers()).toHaveLength(1);
  await expect.poll(() => shop.left()).toEqual([]);
});

test('two runs at once do not see each other', async ({ shop }) => {
  // Each waits until both apps are there, so none can wait for the other to end. Each finds one order of its own, though
  // both write to a file of the same name.
  const isAlone = "readdirSync(process.env.SEEN!).filter((name) => name.startsWith('server-')).length < 2";
  shop.edit('a.spec.ts', '{ writeFileSync }', '{ readdirSync, writeFileSync }');
  const wait = `while (${isAlone}) await new Promise((resolve) => setTimeout(resolve, 50));`;
  const tell = "writeFileSync(process.env.SEEN + '/folder-' + process.pid, process.cwd());";
  shop.edit('a.spec.ts', '  await request.post(url);', `  ${tell}\n  ${wait}\n  await request.post(url);`);
  const both = await Promise.all([shop.check(), shop.check()]);
  for (const { said, exitCode } of both) {
    expect(said).toContain('1 passed');
    expect(exitCode).toBe(0);
  }
  // Two folders of the same project, told apart by their numbers.
  const files = readdirSync(shop.seen).filter((name) => name.startsWith('folder-'));
  const folders = files.map((name) => readFileSync(join(shop.seen, name), 'utf8')).sort();
  expect(folders).toHaveLength(2);
  expect(folders[1]).toBe(folders[0].replace(/-1(\/[^/]+)$/, '-2$1'));
  expect(folders[1]).not.toBe(folders[0]);
  expect(new Set(shop.servers().map(({ port }) => port)).size).toBe(2);
  expect(shop.setups()).toBe(2);
  await expect.poll(() => shop.left()).toEqual([]);
});

test('sets up again only when a file has changed that says so', async ({ shop }) => {
  shop.edit('a.spec.ts', ".toBe('x')", '.toMatch(/^x+$/)');
  await shop.check();
  shop.write({ 'other.txt': '1' });
  await shop.check();
  expect(shop.setups()).toBe(1);
  shop.write({ lock: '2' });
  const { exitCode } = await shop.check();
  expect(exitCode).toBe(0);
  expect(shop.setups()).toBe(2);
});

test('tests and the app see no variable that is not named', async ({ shop }) => {
  shop.write({
    'a.spec.ts': `import { test, expect } from 'everytest';
test('sees', async ({ request }) => {
  const app = await (await request.get(process.env.URL + '/env')).json();
  for (const env of [process.env, app]) {
    expect(env.SHOP_KEY).toBe('marked-key-4711');
    expect(Object.values(env).filter((value) => value === 'decoy-key-0815')).toEqual([]);
  }
});`,
  });
  const { said, exitCode } = await shop.run(['check'], { DECOY_TOKEN: 'decoy-key-0815' });
  expect(said).not.toContain('decoy-key-0815');
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
});

test('a secret that is missing stops the run before anything starts', async ({ shop }) => {
  const { said, exitCode } = await shop.run(['check'], { SHOP_KEY: null });
  expect(said).toContain('everytest.yml asks for the secret `SHOP_KEY`, which is not set here');
  expect(exitCode).toBe(1);
  expect(shop.setups()).toBe(0);
});

test('a secret is in nothing that is printed or left', async ({ shop, project }) => {
  const secret = 'marked "key" 4711';
  shop.edit('everytest.yml', "printf '' > orders", 'printf \'\' > orders; echo "$SHOP_KEY"');
  shop.edit('server.mjs', 'createServer(', 'console.error(process.env.SHOP_KEY); createServer(');
  shop.write({
    'everytest.config.ts': `import { defineConfig } from 'everytest';
export default defineConfig({ outputDir: 'out', use: { trace: 'on' }, reporter: [['list'], ['json', { outputFile: 'report.json' }], ['junit', { outputFile: 'report.xml' }]] });`,
    'a.spec.ts': `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
const key = process.env.SHOP_KEY!;
test('with ' + key, async ({ request, terminal }, info) => {
  console.log(key, JSON.stringify({ key }));
  await request.post(process.env.URL + '/?q=' + encodeURIComponent(key), { data: { key } });
  await terminal.run(['echo', key]);
  writeFileSync(info.outputPath('a.txt'), key);
  expect(key).toBe('another');
});`,
  });
  const { said, exitCode } = await shop.run(['check'], { SHOP_KEY: secret });
  expect(exitCode).toBe(1);
  expect(said).toContain('•••');
  const files = filesIn(shop.directory).filter((path) => !path.endsWith('.ts'));
  expect(files.filter((path) => path.endsWith('.zip'))).toHaveLength(1);
  expect(files.filter((path) => /report\.(json|xml)$/.test(path))).toHaveLength(2);
  // What is left in the folder of the run and in our own files counts as well, but not the server's memory of itself.
  const all = [...files, ...filesIn(project.at('home')), ...filesIn(project.at('cache'))];
  const written = [secret, JSON.stringify(secret).slice(1, -1), encodeURIComponent(secret)];
  const has = (text: string) => written.some((way) => text.includes(way)) || /marked.{0,9}key.{0,9}4711/.test(text);
  expect(has(said)).toBe(false);
  expect(all.filter((path) => has(path) || has(read(path)))).toEqual([]);
});

test('a setup that fails says what it printed, and no test runs', async ({ shop, project }) => {
  shop.edit('everytest.yml', "printf '' > orders", 'echo no such package >&2; exit 7');
  const { said, exitCode } = await shop.check();
  expect(said).toContain('failed (exit status: 7), so no test ran:\n    no such package');
  expect(exitCode).toBe(1);
  expect(shop.servers()).toEqual([]);
  expect(project.has('shop/left.txt')).toBe(false);
});

test('an app that never gets ready is given up and ended', async ({ shop }) => {
  shop.edit('everytest.yml', 'ready: "http://127.0.0.1:{port}"', `ready: "http://127.0.0.1:${await freePort()}"\n    within: 2s`);
  shop.edit('server.mjs', '.listen(process.env.PORT', '.listen(0');
  shop.edit('server.mjs', 'process.env.PORT);', "'0');");
  const { said, exitCode } = await shop.check();
  expect(said).toContain('within 2000ms');
  expect(exitCode).toBe(1);
  expect(shop.servers()).toHaveLength(1);
  const [{ process: id }] = shop.servers();
  await expect.poll(() => isRunning(id)).toBe(false);
});

test('an app that stops in the middle is named', async ({ shop }) => {
  shop.edit('a.spec.ts', '  await request.post(url);', "  await request.get(url + '/die').catch(() => {});");
  const { said, exitCode } = await shop.check();
  expect(said).toContain('`exec node server.mjs` stopped during the run (exit status: 3)');
  expect(exitCode).toBe(1);
});

for (const signal of ['SIGINT', 'SIGKILL'] as const) {
  test(`nothing stays when the command gets ${signal}`, async ({ shop, project }) => {
    shop.edit('a.spec.ts', '1500', '60_000');
    const env = Object.fromEntries(Object.entries({ ...process.env, ...project.env, ...shop.env }).filter(([, value]) => value != null));
    const running = spawn(everytest, ['check'], { cwd: shop.directory, env: env as any, stdio: 'ignore' });
    const ended = new Promise((resolve) => running.on('exit', resolve));
    await expect.poll(() => shop.servers().length, { timeout: 30_000 }).toBe(1);
    await expect.poll(async () => (await shop.left()).length).toBe(2);
    running.kill(signal);
    await ended;
    await expect.poll(() => shop.left(), { timeout: 20_000 }).toEqual([]);
  });
}

test('a failed test waits in its folder and carries on there', async ({ shop }) => {
  // Once it passes, it is tried from the start in the same folder, where the first order still is.
  shop.edit('a.spec.ts', "toBe('x')", 'toMatch(/^x+$/)');
  shop.edit('a.spec.ts', "  writeFileSync('left.txt'", "  expect(await (await request.get(url)).text()).toBe('xx');\n  writeFileSync('left.txt'");
  const first = await shop.check('a.spec.ts');
  expect(first.exitCode).toBe(1);
  // The app and its folder are still there.
  expect(await shop.left()).toHaveLength(2);
  shop.edit('a.spec.ts', "toBe('xx')", 'toMatch(/^x+$/)');
  const second = await shop.check('a.spec.ts');
  expect(second.said).toContain('Carried on');
  expect(second.said).not.toContain('was changed here and by the tests');
  expect(second.exitCode).toBe(0);
});

test('what is kept of a run comes back, as if it had been here', async ({ shop, project }) => {
  const git = (...given: string[]) => execFileSync('git', ['-C', shop.directory, '-c', 'user.name=a', '-c', 'user.email=a@example.com', ...given], { encoding: 'utf8' });
  git('init', '-q', '-b', 'harvest');
  git('remote', 'add', 'origin', 'https://example.com/fruit/shop.git');
  git('add', '.');
  git('commit', '-q', '-m', 'Apples');
  shop.edit('a.spec.ts', "toBe('x')", "toBe('y')");
  expect((await shop.check()).exitCode).toBe(1);
  const [first, ...others] = project.runs('shop');
  expect(others).toEqual([]);
  expect(first.events[0]).toMatchObject({ event: 'run', root: shop.directory, place: 'folder', project: 'example.com/fruit/shop', branch: 'harvest', message: 'Apples' });
  expect(first.events[0].on).toBeUndefined();
  const copy = `shop/.everytest/runs/${first.name}`;
  expect(project.read(`${copy}/sources/a.spec.ts.txt`)).toBe(project.read('shop/a.spec.ts'));
  // Nothing in it means the folder that the tests ran in.
  for (const path of filesIn(project.at(copy))) expect(read(path)).not.toContain(project.at('home'));
  expect(git('status', '--porcelain', '--untracked-files=all')).not.toContain('.everytest/runs');
  // The test waits, and what it does now belongs to the same run.
  shop.edit('a.spec.ts', "toBe('y')", 'toMatch(/^x+$/)');
  expect((await shop.check()).said).toContain('Carried on');
  const again = project.runs('shop');
  expect(again[0].name).toBe(first.name);
  expect(again[0].events.length).toBeGreaterThan(first.events.length);
  expect(again[0].events.slice(1, first.events.length)).toEqual(first.events.slice(1));
});

test('nothing is kept when nobody wants it, or where it cannot be', async ({ shop, project }) => {
  // The app goes on, and has an order more the second time.
  shop.edit('a.spec.ts', "toBe('x')", 'toMatch(/^x+$/)');
  expect((await shop.check('--record', 'false')).exitCode).toBe(0);
  expect(project.has('shop/.everytest/runs')).toBe(false);
  project.write({ 'shop/.everytest/runs/.gitignore': '*\n' });
  chmodSync(project.at('shop/.everytest/runs'), 0o555);
  const { said, exitCode } = await shop.check();
  chmodSync(project.at('shop/.everytest/runs'), 0o755);
  expect(said).toContain('! cannot keep the run in .everytest/runs: ');
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
  expect(project.runs('shop')).toEqual([]);
});

test('a failed test goes on with the app as it was changed', async ({ shop }) => {
  shop.edit('server.mjs', "if (request.url === '/die')", "if (request.url === '/new') response.statusCode = 404;\n  if (request.url === '/die')");
  shop.edit('a.spec.ts', '1500));\n', "1500));\n  await request.post(url);\n  await request.get(url + '/new', { failOnStatusCode: true });\n");
  shop.edit('a.spec.ts', "toBe('x')", 'toMatch(/^x+$/)');
  expect((await shop.check('a.spec.ts')).exitCode).toBe(1);
  shop.edit('server.mjs', '404', '200');
  const { said, exitCode } = await shop.check('a.spec.ts');
  expect(said).toContain('so `exec node server.mjs` is restarted');
  expect(said).toContain('Carried on');
  expect(exitCode).toBe(0);
  expect(shop.setups()).toBe(1);
});

test('a failed test does not go on when the setup has to be done again', async ({ shop }) => {
  shop.edit('a.spec.ts', "toBe('x')", "toBe('y')");
  expect((await shop.check('a.spec.ts')).exitCode).toBe(1);
  shop.edit('a.spec.ts', "toBe('y')", "toBe('x')");
  shop.write({ lock: '2' });
  const { said, exitCode } = await shop.check('a.spec.ts');
  expect(said).toContain('the files that the setup depends on have changed');
  expect(said).not.toContain('Carried on');
  expect(shop.setups()).toBe(2);
  expect(exitCode).toBe(0);
});

test('shows what would run, and starts nothing', async ({ shop }) => {
  const { stdout, exitCode } = await shop.run(['sandbox']);
  expect(stdout).toContain('app      exec node server.mjs  (until http://127.0.0.1:{port} answers)');
  expect(stdout).toContain('secret   SHOP_KEY  (is set)');
  expect(stdout).not.toContain('marked-key-4711');
  expect(exitCode).toBe(0);
  expect((await shop.run(['sandbox'], { SHOP_KEY: null })).exitCode).toBe(1);
  expect(shop.setups()).toBe(0);
  expect(shop.servers()).toEqual([]);
});

test('says that tests do not go to other machines yet', async ({ shop }) => {
  const needs = 'needs:\n  "ios/**": mac\n';
  const says = '`needs` of everytest.yml does nothing yet, so all tests run on the same machine';
  shop.write({ 'everytest.yml': needs, 'a.spec.ts': "import { test } from 'everytest';\ntest('one', () => {});" });
  const { said, exitCode } = await shop.check();
  expect(said).toContain(says);
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
  expect((await shop.run(['sandbox'])).stdout).toContain('needs    ios/** on mac  (not followed yet)');
});

test('a coding agent runs tests the same way', async ({ shop }) => {
  const calls = [
    { method: 'initialize', id: 1, params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'selftest', version: '1' } } },
    { method: 'notifications/initialized' },
    { method: 'tools/call', id: 2, params: { name: 'run_tests', arguments: {} } },
  ];
  const lines = calls.map((call) => JSON.stringify({ jsonrpc: '2.0', ...call })).join('\n');
  const { stdout } = await shop.ask(lines);
  expect(stdout).toContain('1 passed');
  expect(shop.servers()).toHaveLength(1);
  await expect.poll(() => shop.left()).toEqual([]);
});

test('says what is wrong in the file, with its line', async ({ shop }) => {
  shop.edit('everytest.yml', '  app:', '  apps:');
  const { said, exitCode } = await shop.check();
  expect(said).toContain('everytest.yml:5: `apps` means nothing in `sandbox`; did you mean `app`?');
  expect(exitCode).toBe(1);
  expect(shop.setups()).toBe(0);
});
