import { chmodSync, rmSync } from 'node:fs';
import { everytest, expect, Project, test as base } from '../project';

const test = base.extend<{ made: Project }>({
  // The page is looked at without what the tests left elsewhere, as if it had been downloaded.
  made: async ({ project }, use) => {
    project.write({
      'everytest.config.ts': `export default {
        reporter: 'html', expect: { timeout: 500 }, projects: [{ name: 'web' }],
        use: { screenshot: 'on', video: 'on', trace: 'on' },
      };`,
      'shop.spec.ts': `import { test, expect } from 'everytest';
        // The video begins with the page, which is later than the test.
        test.beforeEach(() => new Promise((done) => setTimeout(done, 2000)));
        test('pays', async ({ page }) => {
          console.log('\\x1b[32mpaying\\x1b[0m');
          await page.setContent('<body style="background: rgb(0, 0, 255)">');
          await page.waitForTimeout(1500);
          await page.evaluate(() => { document.body.style.background = 'rgb(255, 0, 0)'; });
          await page.waitForTimeout(1500);
          await expect(page.getByText('</script><b id="broken">Paid')).toBeVisible();
        });
        test('looks around', async ({ page }) => { await page.setContent('Welcome'); });
        test.skip('is not ready', () => {});`,
    });
    const { exitCode, said } = await project.check();
    expect(exitCode).toBe(1);
    expect(said).toContain('The report: playwright-report/index.html');
    rmSync(project.at('test-results'), { recursive: true });
    await use(project);
  },
});

const address = (project: Project) => `file://${project.at('playwright-report/index.html')}`;

test('the page begins with what failed, its picture and its steps', async ({ made, page }) => {
  await page.goto(address(made));
  await expect(page.locator('header')).toContainText('1 failed, 1 passed, 1 skipped');
  await expect(page.getByRole('main').getByRole('heading', { name: 'pays' })).toBeVisible();
  await expect(page.locator('.error')).toContainText('</script><b id="broken">Paid');
  await expect(page.locator('#broken')).toHaveCount(0);
  await expect(page.locator('.steps')).toContainText('page.setContent()');
  await expect(page.locator('.again code')).toHaveText('everytest check shop.spec.ts:4');
  await expect.poll(() => page.locator('.screen img').evaluate((picture: HTMLImageElement) => picture.naturalWidth)).toBeGreaterThan(300);
  await page.getByText('Printed').click();
  await expect(page.getByText('paying', { exact: true })).toBeVisible();
});

test('a step shows its moment in the video', async ({ made, page, context }) => {
  await page.goto(address(made));
  const reader = await context.newPage();
  /** What is in the middle of the video. */
  const color = async () => {
    const picture = (await page.locator('video').screenshot()).toString('base64');
    return await reader.evaluate(async (picture) => {
      const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${picture}`)).blob());
      const canvas = new OffscreenCanvas(1, 1).getContext('2d')!;
      canvas.drawImage(image, -Math.floor(image.width / 2), -Math.floor(image.height / 3));
      const [red, , blue] = canvas.getImageData(0, 0, 1, 1).data;
      return red > 200 && blue < 60 ? 'red' : blue > 200 && red < 60 ? 'blue' : 'neither';
    }, picture);
  };
  const steps = page.locator('.steps button');
  // It begins while the page is still blue, long after the test did.
  await steps.filter({ hasText: 'page.evaluate' }).click();
  await expect.poll(color).toBe('blue');
  await steps.filter({ hasText: 'toBeVisible' }).click();
  await expect.poll(color).toBe('red');
});

test('tests can be found, on a phone too', async ({ made, page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto(address(made));
  await expect(page.getByRole('main')).toBeHidden();
  await page.getByLabel('Find a test').fill('around');
  await expect(page.locator('#list button')).toHaveCount(1);
  await page.locator('#list button').click();
  await expect(page.getByRole('main').getByRole('heading', { name: 'looks around' })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
  await page.getByRole('button', { name: 'All tests' }).click();
  await expect(page.getByRole('main')).toBeHidden();
});

test('the page looks for files where the config or the variable says', async ({ project }) => {
  project.write({
    'everytest.config.ts': `export default { reporter: [['html', { attachmentsBaseURL: 'https://files.test/config/' }]] };`,
    'one.spec.ts': `import { test } from 'everytest';
      test('attaches', async ({}, info) => { await info.attach('notes', { body: 'by hand', contentType: 'text/plain' }); });`,
  });
  const page = async (env = {}) => {
    const run = await project.run([everytest, 'check', '--no-session'], { PLAYWRIGHT_HTML_OUTPUT_DIR: 'mine', ...env });
    expect(run.exitCode).toBe(0);
    return project.read('mine/index.html');
  };
  expect(await page()).toContain('"https://files.test/config/1"');
  expect(await page({ PLAYWRIGHT_HTML_ATTACHMENTS_BASE_URL: 'https://files.test/' })).toContain('"https://files.test/1"');
  expect(project.read('mine/data/1')).toBe('by hand');
});

test('a run replaces the files of the one before, and leaves others alone', async ({ project }) => {
  project.write({
    'one.spec.ts': `import { test } from 'everytest';
      test('attaches', async ({}, info) => { await info.attach('notes', { body: 'by hand', contentType: 'text/plain' }); });`,
    'mine/data/precious.txt': 'keep',
  });
  const env = { PLAYWRIGHT_HTML_OUTPUT_DIR: 'mine' };
  const check = () => project.run([everytest, 'check', '--no-session', '--reporter=html'], env);
  expect((await check()).exitCode).toBe(0);
  expect(project.read('mine/data/precious.txt')).toBe('keep');
  expect(project.read('mine/data/1')).toBe('by hand');
  project.edit('one.spec.ts', "await info.attach('notes', { body: 'by hand', contentType: 'text/plain' });", '');
  expect((await check()).exitCode).toBe(0);
  expect(project.has('mine/data/1')).toBe(false);
  expect(project.read('mine/data/precious.txt')).toBe('keep');
});

test('the page opens for somebody at the terminal, as in Playwright', async ({ project, terminal }) => {
  test.skip(process.platform === 'win32', 'the program that opens it cannot be replaced there');
  // It stands in for the program that opens files, which would show a window.
  const opener = '#!/bin/sh\necho "$1" >> "$OPENED"\n';
  project.write({
    'bin/open': opener,
    'bin/xdg-open': opener,
    'one.spec.ts': `import { test, expect } from 'everytest'; test('fails', () => { expect(process.env.GOOD).toBe('1'); });`,
  });
  chmodSync(project.at('bin/open'), 0o755);
  chmodSync(project.at('bin/xdg-open'), 0o755);
  const page = project.at('playwright-report/index.html');
  const env = { ...project.env, OPENED: project.at('opened'), PATH: `${project.at('bin')}:${process.env.PATH}`, CI: '', CLAUDECODE: '', COPILOT_CLI: '' };
  await terminal.run('sh', { cwd: project.directory, env });
  const check = async (name: string, variables: string) => {
    await terminal.submit(`${variables} '${everytest}' check --no-session --reporter=html; echo "${name} is $((40 + 2))"`);
    await expect(terminal.getByText(`${name} is 42`)).toBeVisible();
    return project.has('opened') ? project.read('opened').trim().split('\n').length : 0;
  };
  expect(await check('passing', 'GOOD=1')).toBe(0);
  expect(await check('never', 'PLAYWRIGHT_HTML_OPEN=never')).toBe(0);
  expect(await check('CI', 'CI=1')).toBe(0);
  await check('failing', '');
  await expect.poll(() => project.has('opened') && project.read('opened')).toBe(`${page}\n`);
  await check('always', 'GOOD=1 PLAYWRIGHT_HTML_OPEN=always');
  await expect.poll(() => project.read('opened')).toBe(`${page}\n${page}\n`);
});

test('our page passes the checks of every report', async ({ project }) => {
  const { stdout, exitCode } = await project.run([everytest, 'plugin', 'check', 'html', 'outputFolder=out']);
  expect(stdout).not.toContain('✗');
  expect(exitCode).toBe(0);
  expect(project.read('out/data/1')).toBe('hello');
});

test('a test set aside is neither among the failed nor among the passed', async ({ project, page }) => {
  project.write({
    'everytest.config.ts': `export default { reporter: 'html' };`,
    'everytest.aside.json': JSON.stringify([{ test: 'shop.spec.ts › pays', why: 'The bank is slow', until: '2999-01-01' }]),
    'shop.spec.ts': `import { test } from 'everytest';
      test('pays', () => { throw new Error('no answer'); });
      test('looks around', () => {});`,
  });
  expect((await project.check()).exitCode).toBe(0);
  await page.goto(address(project));
  await expect(page.locator('header')).toContainText('1 set aside, 1 passed');
  await page.getByRole('button', { name: 'Set aside 1' }).click();
  await expect(page.getByRole('main')).toContainText('no answer');
  await expect(page.getByRole('main')).toContainText('Set aside until 2999-01-01: The bank is slow');
});
