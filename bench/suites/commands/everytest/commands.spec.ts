import { readFileSync } from 'node:fs';
import { expect, test as base } from 'everytest';

type Todo = (command: string, options?: { input?: string; env?: Record<string, string> }) => Promise<{ stdout: string; stderr: string; exitCode: number }>;

const test = base.extend<{ todo: Todo }>({
  todo: async ({ terminal }, use, info) => {
    const file = info.outputPath('todos');
    await use((command, { input, env } = {}) => terminal.exec(command, { input, env: { TODO_FILE: file, ...env } }));
  },
});

test('adds a todo', async ({ todo }) => {
  const { stdout, exitCode } = await todo('todo add "Buy milk"');
  expect(exitCode).toBe(0);
  expect(stdout).toBe('added 1\n');
});

test('lists what was added', async ({ todo }) => {
  await todo('todo add "Buy milk"');
  await todo('todo add "Walk the dog"');
  const { stdout } = await todo('todo list');
  expect(stdout).toBe('Buy milk\nWalk the dog\n');
});

test('reads todos from its input', async ({ todo }) => {
  const { stdout } = await todo('todo import', { input: 'Buy milk\nWalk the dog\nRead a book\n' });
  expect(stdout).toBe('now 3\n');
});

test('says that a title is missing', async ({ todo }) => {
  const { stderr, exitCode } = await todo('todo add');
  expect(exitCode).toBe(2);
  expect(stderr).toContain('title is missing');
});

test('keeps its output apart from its errors', async ({ todo }) => {
  const result = await todo('todo show nothing');
  expect(result).toEqual({ stdout: 'looking for nothing\n', stderr: 'no todo nothing\n', exitCode: 1 });
});

test('writes a file', async ({ todo }, info) => {
  await todo('todo add "Buy milk"');
  const { exitCode } = await todo(`todo export '${info.outputPath('exported')}'`);
  expect(exitCode).toBe(0);
  expect(readFileSync(info.outputPath('exported'), 'utf8')).toBe('Buy milk\n');
});

test('reads a variable', async ({ todo }) => {
  const { stdout } = await todo('todo hello', { env: { TODO_USER: 'Ada' } });
  expect(stdout).toBe('Hello, Ada\n');
});

test('works through a pipe', async ({ todo }) => {
  await todo('todo import', { input: 'b\nc\na\n' });
  const { stdout } = await todo('todo list | sort -r | head -1');
  expect(stdout).toBe('c\n');
});
