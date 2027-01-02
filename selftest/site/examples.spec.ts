// Every example is run, or at least read where it needs a phone.
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { CATALOG, FILES, SKILL, blocks, expect, read, steady, test } from './docs';

/** What needs a phone, or an app that only its author has. */
const PHONES = /\b(androidOptions|iosOptions|desktopOptions)\b/;
/** What a config names plugins for, and what `plugin new` calls it. */
const KINDS = { plugins: 'fixture', formats: 'format', secrets: 'secrets', reporter: 'report', studio: 'studio' };
const at = ({ file, line }) => `${file}:${line}`;

for (const file of FILES) {
  // Those of Cypress have a test of their own.
  const all = blocks(file).filter((block) => block.lang === 'ts' && file !== 'site/docs/cypress.md');
  const named = all.filter((block) => block.name);
  // What tests need next to them, such as a schema.
  const files = blocks(file).filter(({ lang }) => lang === 'sql');

  if (file !== 'site/docs/write-a-plugin.md' && named.some((block) => /\.spec\.ts$/.test(block.name))) {
    test(`the tests of ${file}`, async ({ shop }) => {
      for (const { name, code } of [...named, ...files]) shop.write(name, code);
      const needsPhone = named.some(({ code }) => PHONES.test(code));
      const { exitCode, said } = await shop.check(...(needsPhone ? ['--list'] : ['--continue', 'never']));
      expect(said).toMatch(needsPhone ? /^ {2}[1-9]\d* tests$/m : /^ {2}[1-9]\d* passed/m);
      expect(exitCode).toBe(0);
      for (const { code } of blocks(file).filter(({ lang, code }) => lang === 'out' && code.startsWith('$ everytest check'))) {
        expect(steady(said).trim()).toBe(steady(code).split('\n').slice(1).join('\n').trim());
      }
    });
  }

  for (const block of all.filter((block) => !/\.spec\.ts$/.test(block.name))) {
    test(`the code at ${at(block)}`, async ({ shop }) => {
      const { code } = block;
      const isConfig = /^use: /.test(code) || code.includes('defineConfig(');
      const steps = isConfig || code.startsWith('import ') || code.startsWith('test(') ? '' : code;
      const imports = code.startsWith('import ') && !isConfig ? code : "import { test, expect } from 'everytest';\n";
      const { code: server } = blocks('site/docs/api.md').find((block) => block.name === 'everytest.config.ts')!;
      if (/^test\(.*(page|request)/.test(code)) shop.write('everytest.config.ts', server);
      if (/^use: /.test(code)) shop.write('everytest.config.ts', `export default { ${code} };`);
      else if (isConfig) shop.write('everytest.config.ts', code);
      shop.write('tests/it.spec.ts', code.startsWith('import ') && code.includes('test(') ? code : code.startsWith('test(') ? imports + code : `${imports}test('it', async ({ ${code.match(/\b(database|desktop)\./)?.[1] ?? 'terminal'} }) => {\n${steps}});\n`);
      if (code.includes('database.')) for (const { name, code } of [...files, ...named.filter(({ name }) => name === 'everytest.config.ts')]) shop.write(name, code);
      const needsMore = PHONES.test(code) || /sqliteOptions|DATABASE_URL|REDIS_URL|MONGODB_URL|RABBITMQ_URL|kafkaOptions|mailOptions|s3Options|s3\.address|mail\.to|desktop\.|_electron|'powershell'/.test(code);
      const [, key, plugin] = (isConfig && /^ {2}(\w+): .*'(\.\/tools\/[\w-]+\.mjs)'/m.exec(code)) || [];
      if (plugin) {
        expect((await shop.run(['everytest', 'plugin', 'new', KINDS[key], plugin])).exitCode).toBe(0);
        const sha256 = createHash('sha256').update(readFileSync(join(shop.folder, plugin))).digest('hex');
        shop.write('everytest.lock', JSON.stringify({ programs: { [plugin]: { sha256 } } }));
      }
      const { exitCode, said } = await shop.run(['everytest', 'check', ...(needsMore ? ['--list'] : ['--continue', 'never'])], plugin && { env: { CI: '1' } });
      expect(said).toMatch(/^ {2}1 (tests|passed)/m);
      expect(exitCode).toBe(0);
    });
  }
}

test('the project of Cypress runs, with the options that the docs name', async ({ shop }) => {
  const file = 'site/docs/cypress.md';
  for (const { name, code } of blocks(file).filter(({ name }) => name)) shop.write(name, code);
  shop.write('package.json', '{ "devDependencies": { "cypress": "16.7.0" } }');
  const server = spawn('node', ['server.mjs'], { cwd: shop.folder, env: { ...process.env, PORT: shop.port }, stdio: 'ignore' });
  try {
    await expect.poll(() => fetch(`http://localhost:${shop.port}/`).then(({ ok }) => ok, () => false)).toBe(true);
    for (const options of [[], ['--spec', 'cypress/e2e/cart*', '--env', 'stage=test', '--config', 'retries=2']]) {
      const { exitCode, said } = await shop.check(...options);
      expect(said).toMatch(/^ {2}1 passed/m);
      expect(exitCode).toBe(0);
    }
    const missing = await shop.check('--spec', 'cypress/e2e/other/*');
    expect(missing.exitCode).toBe(1);
  } finally {
    server.kill();
  }
  const [, count, names] = read(file).match(/These (\d+) do the same here: (.*)/)!;
  expect(names.match(/`--[a-z\d-]+`/g)).toHaveLength(Number(count));
});

test('a missing row looks as the docs show it', async ({ shop }) => {
  shop.write('it.spec.ts', `import { test, expect } from 'everytest';
test('it', async ({ database }) => {
  await database.run('CREATE TABLE orders (id INTEGER PRIMARY KEY, customer INTEGER, total REAL)');
  await database.insert('orders', { customer: 1, total: 12.5 });
  await expect(database.table('orders')).toContainRow({ customer: 1, total: 20 }, { timeout: 300 });
});`);
  const [shown] = blocks('site/docs/database.md').filter((block) => block.lang === 'out');
  const { said } = await shop.check('--continue', 'never');
  expect(steady(said).replace(/ +$/gm, '')).toContain(steady(shown.code).trim());
});

for (const plugin of CATALOG) {
  test(`the example of the ${plugin.name} plugin`, async ({ shop }) => {
    shop.write('tests/it.spec.ts', plugin.example.join('\n'));
    shop.write('everytest.config.ts', blocks('site/docs/web.md').find((block) => block.name === 'everytest.config.ts')!.code);
    // Nor is there an app with a sign-up page, or a server that the example does not name.
    const isOnlyRead = PHONES.test(plugin.example.join('\n')) || ['redis', 'mongodb', 'rabbitmq', 'kafka', 'mail', 's3'].includes(plugin.id);
    const { said } = await shop.check(...(isOnlyRead ? ['--list'] : ['--continue', 'never']));
    expect(said).toMatch(isOnlyRead ? /^ {2}1 tests$/m : /^ {2}1 passed/m);
  });
}

test('a failure looks as the docs show it', async ({ shop }) => {
  const [shown] = blocks('site/docs/failures.md').filter((block) => block.lang === 'out');
  const step = "  await page.getByRole('button', { name: 'Save the order' }).click();";
  shop.write('checkout.spec.ts', `import { test, expect } from '@playwright/test';\n\ntest('saves the order', async ({ page }) => {\n  await page.goto('/checkout');\n${step}\n});\n`);
  shop.write('playwright.config.ts', `export default { use: { baseURL: 'http://localhost:3000', actionTimeout: 1200 }, webServer: { command: 'npm start', url: 'http://localhost:3000' } };`);
  const { exitCode, said } = await shop.check('--continue', 'never');
  expect(exitCode).toBe(1);
  const report = steady(said).split('\n\n').slice(1, -1).join('\n\n');
  expect(report.replaceAll(shop.port, '3000').trim()).toBe(steady(shown.code).trim());
});

test('a fix carries on as the docs show it', async ({ shop }) => {
  const file = 'site/docs/carry-on.md';
  const [kept, carried] = blocks(file).filter((block) => block.lang === 'out');
  const source = (button: string) => `import { test, expect } from '@playwright/test';

test('places an order', async ({ page }) => {
  await page.goto('/cart');
  await page.waitForTimeout(1200);
  await page.getByRole('button', { name: '${button}' }).click({ timeout: 300 });
  await expect(page.getByText('Order placed')).toBeVisible();
});
`;
  shop.write('playwright.config.ts', `export default { use: { baseURL: 'http://localhost:3000' }, webServer: { command: 'npm start', url: 'http://localhost:3000' } };`);
  shop.write('checkout.spec.ts', source('Buy now'));
  const command = blocks(file).find((block) => block.lang === 'sh')!.code.trim().split(' ');
  expect(steady((await shop.run(command)).said)).toContain(steady(kept.code).trim());
  shop.write('checkout.spec.ts', source('Place order'));
  expect(steady((await shop.run(command)).said).trim()).toBe(steady(carried.code).trim());
});

for (const file of FILES) {
  const lines = blocks(file).filter((block) => block.lang === 'sh').flatMap((block) => block.code.split('\n'));
  const commands = lines.map((line) => line.replace(/ #.*/, '')).filter((line) => /(^|[ /])everytest (check|stop|mcp|test|profile|appium)\b/.test(line));
  if (commands.length > 0) {
    test(`the commands of ${file}`, async ({ shop }) => {
      shop.write('it.spec.ts', "import { test } from 'everytest'; test('it', () => {});");
      const known = (await shop.run(['everytest', '--help'])).said;
      for (const command of commands) {
        const given = command.match(/everytest ((?:check|stop|mcp|test|profile|appium)\b.*)$/)![1].match(/(?:"[^"]*"|'[^']*'|[^\s"'])+/g)!.map((word) => word.replace(/"([^"]*)"|'([^']*)'/g, '$1$2'));
        expect(known).toMatch(new RegExp(`^  ${given[0]} `, 'm'));
        if (given[0] === 'stop') expect((await shop.run(['everytest', ...given])).exitCode).toBe(0);
        if (given[0] === 'profile') {
          await shop.check();
          await shop.run(['cp', '.everytest/last-run.json', 'before.json']);
          expect((await shop.run(['everytest', ...given])).exitCode, command).toBe(0);
        }
        // `--ui` opens a window: selftest/core has a stand-in for it.
        if (given.includes('--ui')) continue;
        // `--on` needs a machine: selftest/remote has one.
        if (given[0] !== 'check' || given.includes('--only-changed') || given.includes('--last-failed') || given.includes('--on')) continue;
        const { exitCode, said } = await shop.run(['everytest', ...given, '--list', '--pass-with-no-tests'].filter((word, i, all) => all.indexOf(word) === i));
        expect(said).toMatch(/\d+ tests/);
        expect(exitCode).toBe(0);
      }
    });
  }
}

test('the options are there, and those said to be missing are not', async ({ shop }) => {
  let help = '';
  for (const command of [[], ['check'], ['stop'], ['login'], ['cloud', 'allow'], ['cloud', 'runs'], ['cloud', 'run'], ['cloud', 'wait'], ['cloud', 'stop'], ['cloud', 'again'], ['profile'], ['prove'], ['case'], ['fix'], ['server', 'setup'], ['server', 'link'], ['server', 'backup'], ['server', 'restore'], ['appium']]) help += (await shop.run(['everytest', ...command, '--help'])).said;
  const known = new Set(help.match(/(?<![\w-])--?[a-z][a-z-]*/g));
  const MISSING = read('site/docs/playwright.md').match(/\*\*Options:\*\* these are an error: (.*)/)![1].match(/--[a-z-]+/g)!;
  const OTHERS = ['--release', '--manifest-path', '--with-deps', '--only-shell', '--no-install', '--repo', '--port', '--strip-components', '--mail-from', '--mail-rcpt', '--upload-file', '--detach', '--permission-mode', '--max-budget-usd', '--mcp-config', '--transport', '--header', '--allowed', '--append', '--groups', '--rm', '--prefix', '--yes', '--format', '--volumes', '--rmi', '--now'];
  for (const file of FILES) {
    const said = read(file).replace(/<section data-tab[^]*?<\/section>/g, '').match(/(?<![\w-])--[a-z][a-z-]*/g) ?? [];
    const own = file === 'site/docs/cypress.md' ? read('crates/cli/src/cypress.rs').match(/(?<![\w-])--[a-z][a-z-]*/g)! : [];
    const wrong = said.filter((option) => !known.has(option) && !own.includes(option) && ![...MISSING, ...OTHERS, '--color'].includes(option));
    expect(wrong, file).toEqual([]);
  }
  // `everytest profile` has a `--trace` of its own.
  const { said } = await shop.run(['everytest', 'check', '--help']);
  expect(said.split(/[\s,]+/).filter((option) => MISSING.includes(option))).toEqual([]);
  expect(known.has('-x')).toBe(true);
});

test('the options for code come from the plugins', () => {
  for (const { id, options } of CATALOG.filter((plugin) => plugin.options.under)) {
    const source = read(`plugins/${id}/src/${{ terminal: 'terminal', desktop: 'session' }[id] ?? 'main'}.rs`);
    const fields = source.match(/struct Options \{([^]*?)\n\}/)![1].matchAll(/^ {4}(\w+):/gm);
    const names = [...fields].map(([, name]) => name.replace(/_(\w)/g, (_, letter) => letter.toUpperCase()));
    // `timeout` is only for `run()`.
    const camel = names.filter((name) => id !== 'terminal' || name !== 'timeout');
    const told = options.list.flatMap(([name]) => name.split(', '));
    expect([...told].sort(), id).toEqual(camel.sort());
    for (const file of FILES) {
      const used = [...read(file).matchAll(new RegExp(`${options.under}: \\{ ([^}]*) \\}`, 'g'))];
      const keys = used.flatMap(([, inside]) => [...inside.matchAll(/(\w+): /g)].map(([, key]) => key));
      expect(keys.filter((key) => !told.includes(key)), file).toEqual([]);
    }
  }
});

test('what is said to be in the repository is there', async ({ shop }) => {
  for (const file of FILES) {
    const paths = [...read(file).matchAll(/(?:blob\/main\/|`(?=(?:site|skills|examples|crates|plugins|bench)[/`]))([\w./-]+)/g)].map(([, path]) => path);
    for (const path of paths) expect((await shop.run(['test', '-e', `${process.cwd()}/../../${path}`])).exitCode, `${file}: ${path}`).toBe(0);
  }
  expect(read(SKILL)).toContain('`examples/`');
});
