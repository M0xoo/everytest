import fs from 'node:fs';
import { test, expect } from 'everytest';

// PowerShell alone takes up to 8.5 s to its first prompt on a busy machine.
const STARTS = 30_000;

test('cmd', async ({ terminal }) => {
  await terminal.run('set /p name=Name? & call echo Hello %name%');
  await expect(terminal.getByText('Name?')).toBeVisible();
  await terminal.submit('Ada');
  await expect(terminal.getByText('Hello Ada')).toBeVisible();
  await expect(terminal).toHaveExitCode(0);
});

test('powershell', async ({ terminal }) => {
  await terminal.run(['powershell', '-NoProfile', '-NoLogo'], { columns: 100, rows: 20 });
  await expect(terminal.getByText(/^PS .*>/)).toBeVisible({ timeout: STARTS });
  await terminal.submit('Write-Host -ForegroundColor Green "ready 日本 😀"');
  await expect(terminal.getByText(/^ready/)).toHaveStyle({ color: 'bright green' });
  await terminal.resize({ columns: 60 });
  await terminal.submit('$Host.UI.RawUI.WindowSize.Width');
  await expect(terminal.getByText(/^60$/)).toBeVisible();
  await terminal.submit('ping -n 600 127.0.0.1');
  await expect(terminal.getByText(/^Reply from/).first()).toBeVisible();
  await terminal.press('Control+c');
  await expect(terminal.getByText('Control-C')).toBeVisible();
  // PowerShell forgets what was typed before it asks again.
  await expect(terminal.getByText(/^PS .*> *$/)).toBeVisible();
  await terminal.submit('exit 4');
  await expect(terminal).toHaveExitCode(4);
});

test('node, started directly', async ({ terminal }) => {
  await terminal.run(['node', '-e', 'process.stdin.setRawMode(true); console.log(process.stdout.columns, process.stdout.isTTY); process.stdin.once("data", (key) => { console.log("key", JSON.stringify(String(key))); process.exit(6) })']);
  await expect(terminal.getByText('80 true')).toBeVisible();
  await terminal.press('ArrowUp');
  await expect(terminal.getByText('key "\\u001b[A"')).toBeVisible();
  await expect(terminal).toHaveExitCode(6);
});

test('the mouse', async ({ terminal }) => {
  await terminal.run(['node', '-e', 'process.stdin.setRawMode(true); process.stdout.write("\\x1b[?1000h\\x1b[?1006h[ OK ]"); process.stdin.on("data", (key) => console.log(JSON.stringify(String(key))))']);
  await terminal.getByText('OK').click();
  await expect(terminal.getByText('[<0;')).toBeVisible();
});

test.describe('evidence', () => {
  test.describe.configure({ mode: 'serial' });
  let folder: string;
  test('is left behind', async ({ terminal }, info) => {
    folder = info.outputDir;
    await terminal.run('echo ready');
    await expect(terminal).toHaveExitCode(0);
  });
  test('can be looked at', () => {
    expect(fs.readFileSync(`${folder}/test-finished-1.png`, 'base64')).toMatch(/^iVBORw0KGgo/);
    expect(fs.readFileSync(`${folder}/video.gif`, 'base64')).toMatch(/^R0lGODlh/);
    expect(fs.readFileSync(`${folder}/video.cast`, 'utf8')).toContain('ready');
  });
});

test('typed ahead of the prompt', async ({ terminal }) => {
  await terminal.run(['powershell', '-NoProfile', '-NoLogo']);
  await expect(terminal.getByText(/^PS .*>/)).toBeVisible({ timeout: STARTS });
  await terminal.submit('Start-Sleep 2');
  await terminal.submit('exit 4');
  await expect(terminal).toHaveExitCode(4);
});
