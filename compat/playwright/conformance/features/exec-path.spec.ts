import { expect, test } from '@playwright/test';
import { execFileSync, fork, spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { writeFileSync } from 'node:fs';
import { basename } from 'node:path';

const script = (name: string, text: string) => {
  const path = test.info().outputPath(name);
  writeFileSync(path, text);
  return path;
};

test('execPath is Node', () => {
  expect(basename(process.execPath)).toMatch(/^node/);
});

test('argv starts with Node', () => {
  expect(basename(process.argv[0])).toMatch(/^node/);
});

test('spawn runs a script', async () => {
  const child = spawn(process.execPath, [script('a.cjs', 'console.log(process.argv[2])'), 'hello']);
  let said = '';
  child.stdout.on('data', (data) => (said += data));
  const [code] = await once(child, 'close');
  expect([code, said]).toEqual([0, 'hello\n']);
});

test('the synchronous ones run a script', () => {
  expect(execFileSync(process.execPath, ['-e', 'process.stdout.write(`${1 + 1}`)'], { encoding: 'utf8' })).toBe('2');
  expect(spawnSync(process.execPath, ['-e', 'process.exit(3)']).status).toBe(3);
});

test('fork talks to a script', async () => {
  const child = fork(script('b.cjs', "process.on('message', (said) => { process.send(said + 1); process.disconnect(); })"));
  child.send(1);
  const [answer] = await once(child, 'message');
  expect(answer).toBe(2);
});
