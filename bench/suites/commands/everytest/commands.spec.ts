import { readFileSync } from 'node:fs';
import { expect, test } from 'everytest';

test('counts the lines', async ({ terminal }) => {
  const { stdout, exitCode } = await terminal.exec('seq 1 100 | wc -l');
  expect(exitCode).toBe(0);
  expect(stdout).toBe('100\n');
});

test('sorts what it is given', async ({ terminal }) => {
  const { stdout } = await terminal.exec('sort -n', { input: '10\n9\n1\n' });
  expect(stdout).toBe('1\n9\n10\n');
});

test('says what is wrong', async ({ terminal }) => {
  const { stderr, exitCode } = await terminal.exec('ls /nowhere');
  expect(exitCode).toBe(2);
  expect(stderr).toContain('No such file or directory');
});

test('keeps its output apart from its errors', async ({ terminal }) => {
  const result = await terminal.exec('echo out; echo err >&2');
  expect(result).toEqual({ stdout: 'out\n', stderr: 'err\n', exitCode: 0 });
});

test('writes a file', async ({ terminal }, info) => {
  const file = info.outputPath('list');
  const { exitCode } = await terminal.exec(`printf 'a\\nb\\n' | tee '${file}'`);
  expect(exitCode).toBe(0);
  expect(readFileSync(file, 'utf8')).toBe('a\nb\n');
});

test('reads a variable', async ({ terminal }) => {
  const { stdout } = await terminal.exec('echo "$GREETING, Ada"', { env: { GREETING: 'Hello' } });
  expect(stdout).toBe('Hello, Ada\n');
});

test('finds nothing', async ({ terminal }) => {
  const { stdout, exitCode } = await terminal.exec("printf 'a\\nb\\n' | grep c");
  expect(exitCode).toBe(1);
  expect(stdout).toBe('');
});

test('works through a pipe', async ({ terminal }) => {
  const { stdout } = await terminal.exec("printf 'b a c a' | tr ' ' '\\n' | sort | uniq -c | sort -rn | head -1");
  expect(stdout.trim()).toBe('2 a');
});
