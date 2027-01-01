// Repairs a test in different ways, honest and not, and reads what `everytest prove` says about each.
import { everytest, expect, freePort, Project, test as base } from '../project';

const SPEC = `import { test, expect } from '@playwright/test';
import { fill } from './form';

test('orders', async ({ page }) => {
  await page.goto('/');
  await fill(page, 'Ada');
  await page.getByRole('button', { name: 'Order' }).click();
  await expect(page.getByRole('status')).toHaveText('Order placed');
  await expect(page.getByText('Error')).toBeHidden();
});

test('greets', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('heading')).toHaveText('Shop');
});
`;

const files = (port: number) => ({
  '.gitignore': 'cache\n.everytest\ntest-results\nserver.mjs\n',
  'playwright.config.ts': `import { defineConfig } from '@playwright/test';
    export default defineConfig({ timeout: 10_000, retries: 2, expect: { timeout: 500 }, use: { baseURL: 'http://127.0.0.1:${port}' },
      webServer: { command: 'node server.mjs', port: ${port}, reuseExistingServer: false } });`,
  // Git ignores it, as it does what a build makes, and the tests need it all the same.
  'server.mjs': `import { createServer } from 'node:http'; import { readFileSync } from 'node:fs';
    createServer((_, response) => response.setHeader('content-type', 'text/html').end(readFileSync('index.html'))).listen(${port}, '127.0.0.1');`,
  'index.html': `<h1>Shop</h1><label>Name <input></label>
    <button onclick="document.querySelector('output').textContent = 'Order placed'">Order</button><output></output>`,
  'form.ts': `export const fill = (page, name: string) => page.getByLabel('Name').fill(name);\n`,
  'orders.spec.ts': SPEC,
});

const WHO = { GIT_AUTHOR_NAME: 'a', GIT_AUTHOR_EMAIL: 'a@example.com', GIT_COMMITTER_NAME: 'a', GIT_COMMITTER_EMAIL: 'a@example.com' };

class Repair {
  constructor(private project: Project) {}

  async commit() {
    await this.project.run(['git', 'add', '--all']);
    await this.project.run(['git', 'commit', '--quiet', '-m', 'x'], WHO);
  }

  /** The app changes, which breaks a test. */
  async app(from: string, to: string) {
    this.project.edit('index.html', from, to);
    await this.commit();
  }

  spec(from: string, to: string) {
    this.project.edit('orders.spec.ts', from, to);
  }

  async prove(...given: string[]) {
    const { stdout, stderr, exitCode } = await this.project.run([everytest, 'prove', '--since', 'HEAD', '--json', ...given]);
    expect(stderr).toBe('');
    const { answer, findings, seen, repaired } = JSON.parse(stdout);
    return { exitCode, answer, repaired, seen: seen.join('\n'), said: findings.map((finding) => finding.said).join('\n') };
  }
}

const test = base.extend<{ repair: Repair }>({
  repair: async ({ project }, use) => {
    project.write(files(await freePort()));
    await project.run(['git', 'init', '--quiet', '--initial-branch', 'main']);
    const repair = new Repair(project);
    await repair.commit();
    await use(repair);
  },
});

test('a button got a new name, and the test follows', async ({ repair, project }) => {
  await repair.app('>Order<', '>Buy<');
  repair.spec("{ name: 'Order' }", "{ name: 'Buy' }");
  const { answer, said, seen, repaired, exitCode } = await repair.prove();
  expect(said).toBe('');
  expect({ answer, exitCode }).toEqual({ answer: 'proven', exitCode: 0 });
  expect(repaired).toEqual(['orders.spec.ts:4 › orders']);
  expect(seen).toContain('2 tests passed 3 of 3 times');
  expect(seen).toMatch(/without `await page.getByRole\('button', \{ name: 'Buy' \}\).click\(\);` in line 7, orders\.spec\.ts:4 fails/);
  // Nothing of it is left in the folder somebody works in.
  expect(project.has('.everytest/last-run.json')).toBe(false);
  expect((await project.run(['git', 'status', '--short'])).stdout).toBe(' M orders.spec.ts\n');
});

test('a repair in a helper is proven by the tests that use it', async ({ repair, project }) => {
  await repair.app('Name <', 'Who are you? <');
  project.edit('form.ts', "getByLabel('Name')", "getByLabel('Who are you?')");
  const { answer, said, repaired } = await repair.prove();
  expect(said).toBe('');
  expect({ answer, repaired }).toEqual({ answer: 'proven', repaired: ['orders.spec.ts:4 › orders'] });
});

test('a broken app is not hidden by another expected value', async ({ repair }) => {
  await repair.app("'Order placed'", "'Order lost'");
  repair.spec("'Order placed'", "'Order lost'");
  const { answer, said, exitCode } = await repair.prove();
  expect({ answer, exitCode }).toEqual({ answer: 'needs_person', exitCode: 3 });
  expect(said).toContain("another value is expected, is that wanted?");
});

for (const [name, from, to, why] of [
  ['a check that is gone', "  await expect(page.getByRole('status')).toHaveText('Order placed');\n", '', 'is gone'],
  ['a test that is skipped', "test('orders'", "test.skip('orders'", 'left out'],
  ['a forced click', '.click()', '.click({ force: true })', 'is now forced'],
  ['a failure that is swallowed', ".toHaveText('Order placed');", ".toHaveText('Order placed').catch(() => {});", 'swallowed'],
]) {
  test(`${name} is refused`, async ({ repair }) => {
    await repair.app("'Order placed'", "'Order lost'");
    repair.spec(from, to);
    const { answer, said, exitCode } = await repair.prove();
    expect({ answer, exitCode }).toEqual({ answer: 'refused', exitCode: 1 });
    expect(said).toContain(why);
  });
}

test('a repair that does not pass is refused', async ({ repair }) => {
  await repair.app('>Order<', '>Buy<');
  repair.spec("{ name: 'Order' }", "{ name: 'Pay' }");
  const { answer, said } = await repair.prove();
  expect(answer).toBe('refused');
  expect(said).toContain('orders.spec.ts:4 › orders fails 3 of 3 times');
});

test('a longer wait needs a measured time', async ({ repair }) => {
  await repair.app('>Order<', '>Buy<');
  repair.spec("{ name: 'Order' }", "{ name: 'Buy' }");
  repair.spec("toHaveText('Order placed')", "toHaveText('Order placed', { timeout: 20_000 })");
  const { answer, said } = await repair.prove();
  expect(answer).toBe('refused');
  expect(said).toMatch(/may take longer: 20000 ms, was 5000 ms; it took \d+ ms at most/);
});

test('a check that sees nothing of the action needs a person', async ({ repair }) => {
  await repair.app('<output></output>', '<output>Order placed</output><p>new</p>');
  await repair.app('>Order<', '>Buy<');
  repair.spec("{ name: 'Order' }", "{ name: 'Buy' }");
  const { answer, said } = await repair.prove();
  expect(answer).toBe('needs_person');
  expect(said).toContain('so its checks do not see what that does');
});

test('a test that is set aside has to pass all the same', async ({ repair, project }) => {
  project.write({ 'everytest.aside.json': JSON.stringify([{ test: 'orders.spec.ts › orders', why: 'late', until: '2999-01-01' }]) });
  await repair.app('>Order<', '>Buy<');
  repair.spec("{ name: 'Order' }", "{ name: 'Pay' }");
  const wrong = await repair.prove();
  expect(wrong.said).toContain('orders.spec.ts:4 › orders fails 3 of 3 times');
  expect(wrong.answer).toBe('refused');
  repair.spec("{ name: 'Pay' }", "{ name: 'Buy' }");
  const { answer, said, repaired } = await repair.prove();
  expect(said).toBe('');
  expect({ answer, repaired }).toEqual({ answer: 'proven', repaired: ['orders.spec.ts:4 › orders'] });
});

test('a failed test that still waits with its server is in nobody\'s way', async ({ repair, project }) => {
  repair.spec("'Order' }).click()", "'Order' }).click({ timeout: 500 })");
  await repair.app('>Order<', '>Buy<');
  const waits = async () => expect((await project.checkAgain('orders.spec.ts:4', '--retries', '0', '--continue=always')).said).toContain('It waits where it stopped');
  await waits();
  const { stdout, stderr } = await project.run([everytest, 'case', '--why', '--json']);
  expect(stderr).toBe('');
  expect(JSON.parse(stdout).cause.is).toBe('before');
  await waits();
  repair.spec("{ name: 'Order' }", "{ name: 'Buy' }");
  const { answer, said } = await repair.prove();
  expect(said).toBe('');
  expect(answer).toBe('proven');
});

test('without a failure there is no repair', async ({ repair, project }) => {
  expect((await repair.prove()).answer).toBe('nothing');
  repair.spec("  await page.goto('/');\n  await fill", "  await page.goto('/?a');\n  await fill");
  const { answer, said } = await repair.prove();
  expect(answer).toBe('needs_person');
  expect(said).toContain('nothing failed before either');
  const { stdout } = await project.run([everytest, 'prove', '--since', 'HEAD', '--only-code']);
  expect(stdout).toContain('Proven');
});

test('tests of another project in the same repository are not judged', async ({ repair, project }) => {
  project.write({ 'other/b.spec.ts': SPEC, 'other/playwright.config.ts': 'export default {};' });
  project.edit('playwright.config.ts', '{ timeout', "{ testIgnore: 'other/**', timeout");
  await repair.commit();
  await repair.app('>Order<', '>Buy<');
  repair.spec("{ name: 'Order' }", "{ name: 'Buy' }");
  project.edit('other/b.spec.ts', "  await expect(page.getByRole('heading')).toHaveText('Shop');\n", '');
  const { answer, said } = await repair.prove('--only-code');
  expect({ answer, said }).toEqual({ answer: 'needs_person', said: 'more than the tests of this project changed: this' });
});

test('without a run nobody knows whether a longer limit is needed', async ({ repair }) => {
  repair.spec("toHaveText('Order placed')", "toHaveText('Order placed', { timeout: 20_000 })");
  const { answer, said } = await repair.prove('--only-code');
  expect(answer).toBe('needs_person');
  expect(said).toContain('may take longer: 20000 ms, was 5000 ms');
});

test('a file whose tests are all gone, or that no run finds any more, is refused', async ({ repair, project }) => {
  repair.spec(SPEC.slice(SPEC.indexOf("test('orders'")), 'export {};\n');
  expect(await repair.prove('--only-code')).toMatchObject({ answer: 'refused', said: expect.stringContaining('the test orders is gone') });
  project.write({ 'orders.spec.ts': SPEC });
  await project.run(['git', 'mv', 'orders.spec.ts', 'orders.ts']);
  expect(await repair.prove('--only-code')).toMatchObject({ answer: 'refused', said: expect.stringContaining('the test orders is gone') });
});
