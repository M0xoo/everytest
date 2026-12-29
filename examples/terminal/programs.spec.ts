import fs from 'node:fs';
import { test, expect } from 'everytest';

test('a command and what it printed', async ({ terminal }) => {
  await terminal.run('seq 1 100; exit 3');
  await expect(terminal).toHaveExitCode(3);
  // The screen has the last lines, the output has all of them.
  await expect(terminal.getByText(/^1$/)).toBeHidden();
  await expect(terminal.getByText(/^100$/)).toBeVisible();
  expect((await terminal.output()).split('\n')).toHaveLength(100);
});

test('a question and its answer', async ({ terminal }) => {
  await terminal.run('printf "Name? "; read name; echo "Hello $name"');
  await expect(terminal.getByText('Name? ')).toBeVisible();
  await terminal.submit('Ada');
  await expect(terminal.getByText('Hello Ada')).toBeVisible();
  expect(await terminal.waitForExit()).toBe(0);
});

test('a shell, with colours', async ({ terminal }) => {
  await terminal.run(['/bin/bash', '--norc', '--noprofile', '-i'], { env: { PS1: '> ' } });
  await expect(terminal.getByText('> ')).toBeVisible();
  await terminal.submit(String.raw`printf '\033[1;31mred\033[0m \033[38;2;1;2;3mexact\033[0m\n'`);
  await expect(terminal.getByText(/^red/)).toHaveStyle({ color: 'red', bold: true });
  await expect(terminal.getByText('exact').last()).toHaveStyle({ color: '#010203', bold: false });
  await terminal.type("sh -c 'echo started; exec sleep 100'");
  await terminal.press('Enter');
  await expect(terminal.getByText(/^started$/)).toBeVisible();
  await terminal.press('Control+c');
  await terminal.submit('echo code $?');
  await expect(terminal.getByText('code 130')).toBeVisible();
});

test('a full-screen program', async ({ terminal }) => {
  await terminal.run(['vi', '-u', 'NONE', 'new.txt'], { columns: 60, rows: 12 });
  await expect(terminal.getByText('"new.txt"')).toBeVisible();
  await terminal.press('i');
  await terminal.type('one\ntwo');
  await expect(terminal.row(0)).toHaveText('one');
  await expect(terminal.row(1)).toHaveText('two');
  await terminal.press('Escape');
  await terminal.resize({ rows: 6 });
  await expect(terminal.getByText('two')).toBeVisible();
  await terminal.submit(':q!');
  await expect(terminal).toHaveExitCode(0);
});

test('the mouse', async ({ terminal }) => {
  await terminal.run(String.raw`stty raw -echo; printf '\033[?1000h\033[?1006h[ OK ]'; dd bs=1 count=9 2>/dev/null | cat -v`);
  await terminal.getByText('ok').click();
  await expect(terminal.getByText('^[[<0;3;1M')).toBeVisible();
});

test.describe('options', () => {
  test.use({ terminalOptions: { columns: 100, rows: 30, env: { GREETING: 'hey' } } });

  test('are those of the program', async ({ terminal }) => {
    await terminal.run('stty size; echo $GREETING $TERM');
    await expect(terminal).toHaveText('30 100\nhey xterm-256color');
  });
});

test('two programs at once', async ({ terminal }) => {
  const other = await terminal.newSession({ columns: 40 });
  await terminal.run('mkfifo pipe 2>/dev/null; cat pipe; rm pipe');
  await other.run('while [ ! -p pipe ]; do sleep 0.01; done; echo over there > pipe; tput cols');
  await expect(terminal.getByText('over there')).toBeVisible();
  await expect(other).toHaveText('40');
  await terminal.waitForExit();
});

test('a command without a terminal', async ({ terminal }) => {
  const result = await terminal.exec('cat; echo oops >&2; exit 2', { input: 'in' });
  expect(result).toEqual({ stdout: 'in', stderr: 'oops\n', exitCode: 2 });
});

test('says what is wrong', async ({ terminal }) => {
  await expect(terminal.type('x')).rejects.toThrow('nothing runs in this terminal');
  await terminal.run('echo a a');
  await expect(terminal).toHaveExitCode(0);
  await expect(terminal.type('x')).rejects.toThrow('has ended, with exit code 0');
  await expect(terminal.getByText('a').click()).rejects.toThrow('it is there 2 times');
  await expect(expect(terminal.getByText('b')).toBeVisible({ timeout: 50 })).rejects.toThrow('nothing on the screen matches');
  await expect(expect(terminal).toHaveExitCode(1, { timeout: 50 })).rejects.toThrow('Expected: 1\nReceived: 0');
});

test.describe('evidence', () => {
  test.describe.configure({ mode: 'serial' });
  test.use({ screenshot: 'on', video: 'on' });
  let folder: string;

  test('is left behind', async ({ terminal }, info) => {
    folder = info.outputDir;
    await terminal.run("printf '\\033[32mready\\033[0m'");
    await expect(terminal).toHaveExitCode(0);
  });

  test('can be looked at', () => {
    expect(fs.readFileSync(`${folder}/test-finished-1.png`, 'base64')).toMatch(/^iVBORw0KGgo/);
    expect(fs.readFileSync(`${folder}/video.gif`, 'base64')).toMatch(/^R0lGODlh/);
    expect(fs.readFileSync(`${folder}/video.cast`, 'utf8')).toContain('ready');
  });
});
