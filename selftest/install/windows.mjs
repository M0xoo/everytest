// install.ps1 and the npm package on Windows, from what target/dist has: `node --test selftest/install/windows.mjs`.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';

const port = 48613;
const server = `http://localhost:${port}`;
const installer = join(import.meta.dirname, '../../install.ps1');
const homes = [];
let serving;

before(async () => {
  serving = spawn(process.execPath, [join(import.meta.dirname, 'server.mjs'), `${port}`], { stdio: 'inherit' });
  for (let i = 0; i < 100; i++) {
    if (await fetch(`${server}/everytest`).then(({ ok }) => ok, () => false)) return;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error('the server did not start');
});
after(() => {
  serving.kill();
  for (const home of homes) rmSync(home, { recursive: true, force: true, maxRetries: 5 });
});

/** A user folder and a project of somebody who has nothing yet. */
function user() {
  const path = realpathSync.native(mkdtempSync(join(tmpdir(), 'everytest-home-')));
  homes.push(path);
  const project = join(path, 'shop');
  mkdirSync(join(project, 'tests'), { recursive: true });
  // Every user has it, and Chrome ends without it.
  mkdirSync(join(path, 'AppData/Local'), { recursive: true });
  writeFileSync(join(project, 'package.json'), '{ "name": "shop", "private": true }\n');
  const hello = `import { test, expect } from 'everytest';\ntest('adds', () => { expect(1 + 1).toBe(2); });\n`;
  writeFileSync(join(project, 'tests/hello.spec.ts'), hello);
  const env = {
    ...process.env,
    USERPROFILE: path,
    EVERYTEST_DOWNLOADS: server,
    EVERYTEST_NO_MODIFY_PATH: '1',
    npm_config_registry: server,
    npm_config_update_notifier: 'false',
  };
  const run = (command, more = {}, shell = 'powershell') => {
    const said = spawnSync(shell, ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', command], {
      cwd: project,
      env: { ...env, ...more },
      encoding: 'utf8',
    });
    return { ...said, all: said.stdout + said.stderr };
  };
  const install = (more, shell) => run(`irm ${server}/install.ps1 | iex`, more, shell);
  return { path, project, bin: join(path, '.everytest/bin'), run, install };
}

for (const shell of ['powershell', 'pwsh']) {
  test(`${shell} installs it, and the first test runs`, () => {
    const { bin, run, install } = user();
    const { all, status } = install({}, shell);
    assert.equal(status, 0, all);
    assert.match(all, /Installed everytest \d.*, with the plugins android, (\w+, )*database, desktop\b/);
    assert.ok(existsSync(join(bin, 'everytest-desktop.exe')));
    const checked = run(`& '${bin}\\everytest.exe' check; exit $LASTEXITCODE`);
    assert.match(checked.all, /1 passed/);
    assert.equal(checked.status, 0);
  });
}

test('tests a web page and a program in a terminal', () => {
  const { project, bin, run, install } = user();
  install();
  writeFileSync(
    join(project, 'tests/hello.spec.ts'),
    `import { test, expect } from 'everytest';
test('page', async ({ page }) => {
  await page.goto('data:text/html,<h1>Hello</h1>');
  await expect(page.getByRole('heading')).toHaveText('Hello');
});
test('terminal', async ({ terminal }) => {
  await terminal.run('echo Hello');
  await expect(terminal.getByText('Hello')).toBeVisible();
  await expect(terminal).toHaveExitCode(0);
});
`,
  );
  const { all, status } = run(`& '${bin}\\everytest.exe' check; exit $LASTEXITCODE`);
  assert.match(all, /2 passed/);
  assert.equal(status, 0);
});

test('updates while it runs, and keeps other plugins', async () => {
  const { bin, install } = user();
  install();
  writeFileSync(join(bin, 'everytest-mine.exe'), 'a plugin of my own');
  const running = spawn(join(bin, 'everytest-desktop.exe'), { stdio: ['pipe', 'ignore', 'inherit'] });
  try {
    const { all, status } = install();
    assert.equal(status, 0, all);
    assert.equal(running.exitCode, null);
    running.stdin.end();
    await new Promise((resolve) => running.on('exit', resolve));
  } finally {
    running.kill();
  }
  assert.equal(readFileSync(join(bin, 'everytest-mine.exe'), 'utf8'), 'a plugin of my own');
  install();
  assert.deepEqual(readdirSync(bin).filter((name) => name.startsWith('.')), []);
});

test('takes a version and a folder', () => {
  const { path, install } = user();
  const { all } = install({ EVERYTEST_VERSION: '1.2.3', EVERYTEST_INSTALL: join(path, 'my tools') });
  assert.match(all, /\/download\/v1\.2\.3/);
  assert.match(all, /Put this folder on your PATH: .*my tools\\bin/);
  assert.ok(existsSync(join(path, 'my tools/bin/everytest.exe')));
});

test('takes the preview unless told otherwise, and says so', () => {
  const { install } = user();
  const preview = install().all;
  assert.match(preview, /\/download\/preview/);
  assert.match(preview, /^This is a preview of commit 1234abcd of today\.\r?$/m);
  const latest = install({ EVERYTEST_VERSION: 'latest' }).all;
  assert.match(latest, /\/latest\/download/);
  assert.doesNotMatch(latest, /This is a preview/);
});

test('takes a preview by its version only while it is the newest', () => {
  const { install } = user();
  assert.equal(install({ EVERYTEST_VERSION: '0.0.1-preview.1234abcd' }).status, 0);
  const old = install({ EVERYTEST_VERSION: '0.0.1-preview.00000000' });
  assert.match(old.all, /a newer preview took the place of 0\.0\.1-preview\.00000000/);
  assert.notEqual(old.status, 0);
});

test('a download that was cut changes nothing', () => {
  const { bin, install } = user();
  install();
  const before = readFileSync(join(bin, 'everytest.exe'));
  const { all, status } = install({ EVERYTEST_DOWNLOADS: `${server}/cut` });
  assert.match(all.replace(/\s+/g, ' '), /not installed: the download of .* is damaged/);
  assert.equal(status, 1);
  assert.ok(readFileSync(join(bin, 'everytest.exe')).equals(before));
  assert.deepEqual(readdirSync(bin).filter((name) => name.startsWith('.')), []);
});

test('the installer itself, cut anywhere, does nothing', () => {
  const { path, project, run } = user();
  const script = readFileSync(installer, 'utf8').trimEnd();
  const parts = Array.from({ length: 20 }, (_, part) => script.slice(0, Math.floor((script.length * part) / 20)));
  writeFileSync(join(project, 'parts.json'), JSON.stringify(parts));
  run('foreach ($part in (Get-Content -Raw parts.json | ConvertFrom-Json)) { try { iex $part } catch {} }');
  assert.equal(existsSync(join(path, '.everytest')), false);
});

test('goes away with what the guide says, also while a session of another folder is kept', () => {
  const { path, project, bin, install, run } = user();
  install();
  const guide = readFileSync(join(import.meta.dirname, '../../site/docs/getting-started.md'), 'utf8');
  const [, remove] = guide.match(/^```powershell\r?\n(everytest stop[^`]*)```/m);
  const env = { ...process.env, USERPROFILE: path, CI: undefined };
  const checked = spawnSync(join(bin, 'everytest.exe'), ['check'], { cwd: project, env, encoding: 'utf8' });
  assert.match(checked.stdout, /1 passed/);
  const { all } = run(`$env:Path = '${bin};' + $env:Path; cd $env:USERPROFILE\n${remove}`);
  assert.match(all, /stopped 1 session/);
  for (const folder of ['.everytest', '.cache/everytest']) assert.equal(existsSync(join(path, folder)), false, all);
});

for (const shell of ['powershell', 'pwsh']) {
  // Nobody knows releases.test, and our server answers for any host, as a proxy does.
  const afar = { EVERYTEST_DOWNLOADS: 'http://releases.test' };

  test(`${shell} downloads through the proxy of a company`, () => {
    const { install } = user();
    const known = { EVERYTEST_DOWNLOADS: 'http://closed.test', HTTP_PROXY: server.replace('://', '://ada:p%40ss@') };
    for (const env of [{ HTTP_PROXY: server }, { HTTP_PROXY: server.replace('http://', '') }, known]) {
      const { all, status } = install({ ...afar, ...env }, shell);
      assert.equal(status, 0, all);
      assert.match(all, /Installed everytest \d/);
    }
  });

  test(`${shell} leaves the proxy out where NO_PROXY says so`, () => {
    const { all, status } = user().install({ ...afar, HTTP_PROXY: server, NO_PROXY: 'acme.com,.test' }, shell);
    assert.match(all.replace(/\s+/g, ' '), /not installed: cannot download/);
    assert.equal(status, 1);
  });

  test(`${shell} installs from a folder`, () => {
    const { path, install } = user();
    cpSync(join(import.meta.dirname, '../../target/dist'), join(path, 'releases/download/preview'), { recursive: true });
    const { all, status } = install({ EVERYTEST_DOWNLOADS: join(path, 'releases') }, shell);
    assert.equal(status, 0, all);
    assert.match(all, /Installed everytest \d/);
    const nowhere = install({ EVERYTEST_DOWNLOADS: join(path, 'nowhere') }, shell);
    assert.match(nowhere.all.replace(/\s+/g, ' '), /not installed: cannot copy/);
  });
}

test('says what is wrong', () => {
  const { install, run } = user();
  const nowhere = install({ EVERYTEST_DOWNLOADS: `${server}/nowhere` });
  assert.match(nowhere.all.replace(/\s+/g, ' '), /not installed: cannot download/);
  assert.equal(nowhere.status, 1);
  const unknown = run(`$env:PROCESSOR_ARCHITEW6432 = 'x86'; irm ${server}/install.ps1 | iex`);
  assert.match(unknown.all.replace(/\s+/g, ' '), /there is no build for x86 processors yet/);
});

// It changes the PATH of who runs it.
test('puts it on the PATH once, and keeps what is there', { skip: !process.env.CI && 'only where the computer is thrown away' }, () => {
  const { bin, install, run } = user();
  const read = `(Get-Item HKCU:\\Environment).GetValue('Path', '', 'DoNotExpandEnvironmentNames')`;
  const mine = `Set-ItemProperty HKCU:\\Environment Path '%USERPROFILE%\\mine;C:\\other' -Type ExpandString`;
  const all = `${bin.replaceAll('/', '\\')};%USERPROFILE%\\mine;C:\\other`;
  run(mine);
  const both = run(`irm ${server}/install.ps1 | iex; irm ${server}/install.ps1 | iex; everytest --version`, { EVERYTEST_NO_MODIFY_PATH: '' });
  assert.match(both.stdout, /^everytest \d/m, both.all);
  install({ EVERYTEST_NO_MODIFY_PATH: '' });
  assert.equal(run(read).stdout.trim(), all);
  // On the PATH of one terminal, others do not find it yet.
  run(`${mine}; $env:Path = '${bin.replaceAll('/', '\\')};' + $env:Path; irm ${server}/install.ps1 | iex`, { EVERYTEST_NO_MODIFY_PATH: '' });
  assert.equal(run(read).stdout.trim(), all);
});

test('installs Studio too if asked, in the Start menu', { skip: !process.env.CI && 'only where the computer is thrown away' }, () => {
  const { bin, install, run } = user();
  assert.doesNotMatch(install().all, /Studio/);
  for (let time = 0; time < 2; time++) {
    const { all, status } = install({ EVERYTEST_STUDIO: '1' });
    assert.equal(status, 0, all);
    assert.match(all, /Downloading everytest-studio-windows-/);
    assert.match(all, /with the plugins (?!.*studio)/);
    assert.match(all, /Installed EveryTest Studio, which is in the Start menu/);
  }
  assert.ok(existsSync(join(bin, 'everytest-studio.exe')));
  const entry = `Join-Path ([Environment]::GetFolderPath('Programs')) 'EveryTest Studio.lnk'`;
  const target = run(`(New-Object -ComObject WScript.Shell).CreateShortcut((${entry})).TargetPath; Remove-Item (${entry})`);
  assert.equal(target.stdout.trim().toLowerCase(), join(bin, 'everytest-studio.exe').toLowerCase());
});

test('npx everytest check, with nothing installed', () => {
  const { all, status } = user().run('npx.cmd --yes everytest check; exit $LASTEXITCODE');
  assert.match(all, /1 passed/);
  assert.equal(status, 0);
});

for (const [manager, add, start] of [
  ['npm', 'npm.cmd install --save-dev everytest', 'npx.cmd everytest check'],
  ['pnpm', `Set-Content .npmrc 'registry=${server}'; pnpm.cmd add -D everytest`, 'pnpm.cmd exec everytest check'],
  ['yarn', 'Set-Content yarn.lock $null; yarn.cmd add -D everytest', 'yarn.cmd everytest check'],
  ['bun', 'bun add -d everytest', 'bun x everytest check'],
]) {
  test(`${manager} installs it for a project`, () => {
    const { run } = user();
    const yarn = { YARN_NPM_REGISTRY_SERVER: server, YARN_UNSAFE_HTTP_WHITELIST: 'localhost', YARN_ENABLE_TELEMETRY: '0' };
    const added = run(`${add}; exit $LASTEXITCODE`, yarn);
    assert.equal(added.status, 0, added.all);
    const { all, status } = run(`${start}; exit $LASTEXITCODE`, yarn);
    assert.match(all, /1 passed/);
    assert.equal(status, 0);
  });
}
