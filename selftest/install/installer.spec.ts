import { chmodSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect } from 'everytest';
import { test } from './home';

const read = (home, file: string) => readFileSync(join(home.path, file), 'utf8');

test('installs, and the first test runs', async ({ home }) => {
  const { stdout, exitCode } = await home.install();
  expect(stdout).toMatch(/Installed everytest \d+\.\d+\.\d+\S* in .*\/\.everytest\/bin/);
  expect(exitCode).toBe(0);
  const programs = readdirSync(join(home.path, '.everytest/bin')).sort();
  expect(programs.slice(0, 1)).toEqual(['everytest']);
  expect(programs).toContain('everytest-chromium');
  expect(programs).toContain('everytest-terminal');

  const first = await home.run('. ~/.profile && everytest check');
  expect(first.stdout).toContain('says hello');
  expect(first.stdout).toContain('1 passed');
  expect(first.exitCode).toBe(0);
});

test('a page opens, or the failure names the command that gets a browser', async ({ home }) => {
  await home.install();
  writeFileSync(
    join(home.project, 'tests/page.spec.ts'),
    `import { test, expect } from 'everytest';

test('has a button', async ({ page }) => {
  await page.setContent('<button>Buy milk</button>');
  await expect(page.getByRole('button')).toHaveText('Buy milk');
});
`,
  );
  const { stdout, exitCode } = await home.run(`'${home.program}' check page`);
  if (exitCode === 0) expect(stdout).toContain('1 passed');
  else expect(stdout).toMatch(/there is no browser yet; `npx playwright install (--with-deps )?chromium-headless-shell` downloads one/);
});

for (const [shell, files, start] of [
  ['sh', ['.profile'], 'sh -lc'],
  ['bash', ['.bashrc', '.profile'], 'bash -lc'],
  ['zsh', ['.zshrc'], 'zsh -ic'],
  ['fish', ['.config/fish/conf.d/everytest.fish'], 'fish -c'],
] as const) {
  test(`puts it on the PATH of ${shell}`, async ({ home }) => {
    const { stdout } = await home.install({ SHELL: `/bin/${shell}` });
    for (const file of files) {
      expect(stdout).toContain(join(home.path, file));
      expect(read(home, file)).toContain('$HOME/.everytest/bin');
    }
    const { exitCode } = await home.run(`command -v ${shell}`);
    test.skip(exitCode !== 0, `${shell} is not on this computer`);
    const found = await home.run(`${start} 'command -v everytest'`, { TERM: 'dumb' });
    expect(found.stdout.trim()).toBe(home.program);
  });
}

test('uses the file that a login shell of bash reads', async ({ home }) => {
  writeFileSync(join(home.path, '.bash_profile'), '# mine\n');
  await home.install({ SHELL: '/bin/bash' });
  expect(read(home, '.bash_profile')).toMatch(/^# mine\n[^]*everytest\/bin/);
  expect(existsSync(join(home.path, '.profile'))).toBe(false);
});

test('updates, and adds its line only once', async ({ home }) => {
  await home.install({ SHELL: '/bin/zsh' });
  writeFileSync(home.program, 'an old version');
  writeFileSync(join(home.path, '.everytest/bin/everytest-mine'), 'a plugin of my own');
  const { exitCode } = await home.install({ SHELL: '/bin/zsh' });
  expect(exitCode).toBe(0);
  expect((await home.run(`'${home.program}' --version`)).stdout).toMatch(/^everytest \d/);
  expect(read(home, '.everytest/bin/everytest-mine')).toBe('a plugin of my own');
  expect(read(home, '.zshrc').match(/# everytest/g)).toHaveLength(1);
});

test('takes a version and a folder, and leaves the shell alone', async ({ home }) => {
  const folder = join(home.path, 'my tools');
  const { stdout } = await home.install({ EVERYTEST_VERSION: '1.2.3', EVERYTEST_INSTALL: folder, EVERYTEST_NO_MODIFY_PATH: '1' });
  expect(stdout).toContain('/download/v1.2.3');
  expect(existsSync(join(folder, 'bin/everytest'))).toBe(true);
  expect(existsSync(join(home.path, '.profile'))).toBe(false);
  expect(stdout).toContain('export PATH="$HOME/my tools/bin:$PATH"');
});

test('takes the preview unless told otherwise, and says so', async ({ home }) => {
  const preview = await home.install();
  expect(preview.stdout).toContain('/download/preview');
  expect(preview.stdout).toMatch(/^This is a preview of commit 1234abcd of today\.$/m);
  const latest = await home.install({ EVERYTEST_VERSION: 'latest' });
  expect(latest.stdout).toContain('/latest/download');
  expect(latest.stdout).not.toContain('This is a preview');
});

test('takes a preview by its version only while it is the newest', async ({ home }) => {
  const newest = await home.install({ EVERYTEST_VERSION: '0.0.1-preview.1234abcd' });
  expect(newest.stdout).toContain('/download/preview');
  expect(newest.exitCode).toBe(0);
  const old = await home.install({ EVERYTEST_VERSION: '0.0.1-preview.00000000' });
  expect(old.stderr).toContain('a newer preview took the place of 0.0.1-preview.00000000');
  expect(old.exitCode).toBe(1);
});

test('a download that was cut changes nothing', async ({ home }) => {
  await home.install();
  const before = readFileSync(home.program);
  const { stderr, exitCode } = await home.install({ EVERYTEST_DOWNLOADS: `${home.server}/cut` });
  expect(stderr).toMatch(/not installed: the download of .* is damaged/);
  expect(exitCode).toBe(1);
  expect(readFileSync(home.program).equals(before)).toBe(true);
  expect(readdirSync(join(home.path, '.everytest/bin')).filter((name) => name.startsWith('.'))).toEqual([]);
});

test('the installer itself, cut anywhere, does nothing', async ({ home }) => {
  const script = readFileSync(home.installer, 'utf8');
  for (let part = 1; part < 40; part++) {
    writeFileSync(join(home.path, 'cut.sh'), script.slice(0, Math.floor((script.trimEnd().length * part) / 40)));
    await home.run('sh ~/cut.sh');
  }
  expect(readdirSync(home.path).sort()).toEqual(['cut.sh', 'shop']);
});

test('says what is wrong', async ({ home }) => {
  const nowhere = await home.install({ EVERYTEST_DOWNLOADS: `${home.server}/nowhere` });
  expect(nowhere.stderr).toContain('not installed: cannot download');
  expect(nowhere.exitCode).toBe(1);

  const fake = join(home.path, 'fake');
  mkdirSync(fake);
  writeFileSync(join(fake, 'uname'), '#!/bin/sh\necho riscv64\n');
  chmodSync(join(fake, 'uname'), 0o755);
  const unknown = await home.install({ PATH: `${fake}:${process.env.PATH}` });
  expect(unknown.stderr).toContain('there is no build for riscv64 yet');
});
