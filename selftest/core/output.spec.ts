// What becomes of the files that an earlier run left in its output folder. Playwright does all of this too,
// but for the folders that hold the project, which it deletes.
import { readFileSync, symlinkSync } from 'node:fs';
import { everytest, expect, test } from '../project';

const CONFIG = `import { defineConfig } from '@playwright/test';
export default defineConfig({ globalSetup: './setup.ts', projects: [{ name: 'one' }, { name: 'two', outputDir: 'elsewhere' }] });`;

const FILES = {
  'playwright.config.ts': CONFIG,
  'setup.ts': `import { mkdirSync, writeFileSync } from 'node:fs';
export default () => { mkdirSync('test-results', { recursive: true }); writeFileSync('test-results/of-setup', ''); };`,
  'a.spec.ts': `import { test, expect } from '@playwright/test';
import { existsSync, writeFileSync } from 'node:fs';
test('writes', async ({}, info) => {
  expect(existsSync(info.outputPath('mine'))).toBe(false);
  writeFileSync(info.outputPath('mine'), '');
  expect(process.env.FAILS).toBe(undefined);
});`,
  'test-results/deep/old.spec.ts': `import { test } from '@playwright/test'; test('old', () => {});`,
  'elsewhere/old': '',
};
const OLD = 'test-results/deep/old.spec.ts';

for (const runtime of ['native', 'node']) {
  test.describe(`in ${runtime === 'node' ? 'Node' : 'Rust'}`, () => {
    test.beforeEach(({ project }) => {
      project.env.EVERYTEST_RUNTIME = runtime;
      project.write(FILES);
    });

    test('a run begins with empty folders, after which the global setup may write there', async ({ project }) => {
      for (let round = 0; round < 2; round += 1) {
        expect((await project.check()).stdout).toContain('2 passed');
        expect([OLD, 'elsewhere/old', 'test-results/of-setup'].map((name) => project.has(name))).toEqual([false, false, true]);
      }
    });

    test('--project leaves the folders of the others alone', async ({ project }) => {
      expect((await project.check('--project=one')).stdout).toContain('1 passed');
      expect([OLD, 'elsewhere/old'].map((name) => project.has(name))).toEqual([false, true]);
    });

    test('--last-failed begins with empty folders too', async ({ project }) => {
      expect((await project.run([everytest, 'check', '--no-session', '--project=one'], { FAILS: '1' })).exitCode).toBe(1);
      project.write({ 'test-results/old': '' });
      expect((await project.check('--project=one', '--last-failed')).stdout).toContain('1 passed');
      expect(project.has('test-results/old')).toBe(false);
    });

    test('--list deletes nothing', async ({ project }) => {
      expect((await project.check('--list')).exitCode).toBe(0);
      expect(project.has(OLD)).toBe(true);
    });
  });
}

test('--output and outputDir', async ({ project }) => {
  project.write({ ...FILES, 'given/old': '', 'playwright.config.ts': `export default { outputDir: 'given' };` });
  expect((await project.check('--output=asked/for')).stdout).toMatch(/[12] passed/);
  expect(project.has('given/old')).toBe(true);
  project.write({ 'asked/for/old': '' });
  await project.check('--output=asked/for');
  await project.check();
  expect(['asked/for/old', 'given/old'].map((name) => project.has(name))).toEqual([false, false]);
});

for (const folder of ['.', '..', 'tests', 'tests/../..', 'tests/./', 'itself', 'itself/']) {
  test(`a folder with the project in it is never emptied: ${folder}`, async ({ project }) => {
    project.write({
      'below/tests/a.spec.ts': `import { test } from '@playwright/test'; test('passes', () => {});`,
      'below/tests/notes': 'precious',
      'below/playwright.config.ts': `export default { testDir: 'tests', outputDir: ${JSON.stringify(folder)} };`,
      'notes': 'precious',
    });
    symlinkSync('.', project.at('below/itself'));
    const { said, exitCode } = await project.run(['sh', '-c', 'cd below && "$0" check --no-session', everytest]);
    expect(said).toContain('1 passed');
    expect(exitCode).toBe(0);
    expect(project.read('notes') + project.read('below/tests/notes')).toBe('preciousprecious');
    // A link is no folder: it goes, and what it leads to stays.
    if (!folder.startsWith('itself')) expect(said).toContain('is not emptied, as your tests are in it');
  });
}

test('a link goes, and what it leads to stays', async ({ project }) => {
  project.write({ 'a.spec.ts': `import { test } from '@playwright/test'; test('passes', () => {});`, 'far/away': 'precious' });
  symlinkSync('far', project.at('test-results'));
  expect((await project.check()).stdout).toContain('1 passed');
  expect(readFileSync(project.at('far/away'), 'utf8')).toBe('precious');
  expect(project.has('test-results/away')).toBe(false);
});

test('a kept test carries on with its files', async ({ project }) => {
  project.write({
    'a.spec.ts': `import { test, expect } from '@playwright/test';
import { existsSync, writeFileSync } from 'node:fs';
test('writes', async ({ page }, info) => {
  await page.goto('data:text/html,<p>One</p>');
  if (!existsSync(info.outputPath('mine'))) writeFileSync(info.outputPath('mine'), 'first');
  await page.evaluate(() => { document.title = 'Two'; });
  await expect(page).toHaveTitle('Three', { timeout: 100 });
});`,
  });
  expect((await project.checkAgain('--continue=always')).exitCode).toBe(1);
  project.write({ 'test-results/mark': '' });
  project.edit('a.spec.ts', "toHaveTitle('Three',", "toHaveTitle('Two');\n  await expect(page.locator('p')).toHaveText('Three',");
  expect((await project.checkAgain('--continue=always')).stdout).toMatch(/Carried on[^]*1 failed/);
  expect(project.has('test-results/mark')).toBe(true);
});

for (const runtime of ['native', 'node']) {
  test(`the folders of the tests have the names that Playwright gives them: ${runtime}`, async ({ project }) => {
    const tests = `import { test, expect } from '@playwright/test';
      import { basename } from 'node:path';
      const says = (info: any) => console.log('> ' + basename(info.outputDir));
      test('buys', ({}, info) => { says(info); expect(info.retry).toBe(1); });
      test.describe('a cart_with -- "things"', () => {
        test('pays 5 € in the café, and gets the receipt by mail a moment later', ({}, info) => says(info));
        test('ends here.', ({}, info) => says(info));
      });`;
    project.write({
      'tests/shop_a/buy.now.spec.ts': tests,
      'tests/plain.ts': tests,
      'playwright.config.ts': `export default { testDir: 'tests', testMatch: ['**/*.ts'], retries: 1, projects: [{ name: '' }, { name: 'phone (old)' }] };`,
    });
    project.env.EVERYTEST_RUNTIME = runtime;
    const { stdout } = await project.check();
    const names = [...new Set([...stdout.matchAll(/> (\S+)/g)].map(([, name]) => name))];
    // Playwright 1.66.1 says these.
    const each = [
      'plain.ts-a-cart-with----th-9838b-eipt-by-mail-a-moment-later', 'plain.ts-a-cart-with----things-ends-here-', 'plain.ts-buys',
      'shop_a-buy.now-a-cart-with----things-ends-here-', 'shop_a-buy.now-a-cart-with-bfed1-eipt-by-mail-a-moment-later', 'shop_a-buy.now-buys',
    ];
    const ofProjects = each.flatMap((name) => [name, `${name}-phone-old-`]);
    const again = ofProjects.filter((name) => name.includes('-buys')).map((name) => `${name}-retry1`);
    expect(names.sort()).toEqual([...ofProjects, ...again].sort());
  });
}
