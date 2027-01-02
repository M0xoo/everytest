import fs from 'node:fs';
import path from 'node:path';
import { test, expect } from '@playwright/test';

test.describe('a suite @quick', { tag: '@suite', annotation: { type: 'issue', description: 'of the suite' } }, () => {
  test('a test', { tag: ['@own', '@quick'], annotation: [{ type: 'issue', description: 'of the test' }, { type: 'note' }] }, ({}, info) => {
    expect(info.title).toBe('a test');
    expect(info.titlePath).toEqual(['info.spec.ts', 'a suite @quick', 'a test']);
    expect(info.tags).toEqual(['@quick', '@suite', '@own', '@quick']);
    expect(info.annotations.map(({ type, description }) => `${type} ${description}`))
      .toEqual(['issue of the suite', 'issue of the test', 'note undefined']);
    expect(info.annotations[1].location!.line).toBe(6);
  });
});

test('has an id', ({}, info) => {
  expect(info.testId).toBe(process.env.EXPECTED_ID ?? info.testId);
  expect(info.testId).toMatch(/^[0-9a-f]{20}-[0-9a-f]{20}$/);
});

test('knows its place', ({}, info) => {
  expect(path.basename(info.config.rootDir)).toBe('tests');
  expect(info.config.projects.map((project) => project.name)).toContain(info.project.name);
  expect(info.config.projects.includes(info.project)).toBe(true);
  expect(path.basename(info.project.testDir)).toBe('tests');
  expect(info.outputDir.startsWith(info.project.outputDir)).toBe(true);
  expect(path.basename(info.project.snapshotDir)).toBe('tests');
  expect(path.basename(info.snapshotDir)).toBe('info.spec.ts-snapshots');
  expect(info.snapshotSuffix).toBe(process.platform);
  expect([info.repeatEachIndex, info.status, info.expectedStatus]).toEqual([0, 'passed', 'passed']);
});

test('says why it is slow', ({}, info) => {
  const before = info.timeout;
  test.slow(true, 'much to do');
  test.slow(false, 'not this');
  info.annotations.push({ type: 'mine' });
  expect(info.annotations.map(({ type, description }) => [type, description])).toEqual([['slow', 'much to do'], ['mine', undefined]]);
  expect(info.timeout).toBe(before * 3);
});

test('attaches things', async ({}, info) => {
  const file = info.outputPath('note.txt');
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, 'from a file');
  await info.attach('text', { body: 'short' });
  await info.attach('file', { path: file });
  await info.attach('data', { body: Buffer.from('{}'), contentType: 'application/json' });
  expect(info.attachments.map(({ name, contentType }) => [name, contentType]))
    .toEqual([['text', 'text/plain'], ['file', 'text/plain'], ['data', 'application/json']]);
  expect(info.attachments[0].body!.toString()).toBe('short');
  expect(info.attachments[1].path).not.toBe(file);
  expect(fs.readFileSync(info.attachments[1].path!, 'utf8')).toBe('from a file');
  await expect(info.attach('both', { path: file, body: 'x' })).rejects.toThrow('path');
});

test.describe('once it is over', () => {
  test.describe.configure({ mode: 'serial' });
  let seen: unknown[] = [];
  test.afterEach(({}, info) => { seen = [info.status, info.expectedStatus, info.errors.length, info.error?.message.includes('toBe'), info.duration > 0]; });
  test('expected to fail', async () => {
    test.fail(true, 'for now');
    await new Promise((resolve) => setTimeout(resolve, 5));
    expect(1).toBe(2);
  });
  test('says what came of it', () => expect(seen).toEqual(['failed', 'failed', 1, true, true]));
});

test('skips a step', async () => {
  const done: string[] = [];
  const outcome = await test.step('outer', async (step) => {
    done.push('begun');
    step.skip(done.length === 0, 'not yet');
    await step.attach('of the step', { body: 'x' });
    step.skip(true, 'enough');
    done.push('never');
  });
  expect([outcome, done]).toEqual([undefined, ['begun']]);
});

test('keeps time', async () => {
  const calls: string[] = [];
  const never = setTimeout(() => calls.push('never'), 5);
  clearTimeout(never);
  clearTimeout(undefined);
  setTimeout((...given: string[]) => calls.push(given.join('+')), 1, 'a', 'b');
  setImmediate((given) => calls.push(given), 'soon');
  clearImmediate(setImmediate(() => calls.push('never')));
  await new Promise<void>((resolve) => {
    let ticks = 0;
    const interval = setInterval(() => {
      calls.push(`tick ${++ticks}`);
      if (ticks < 3) return;
      clearInterval(interval);
      resolve();
    }, 20);
    interval.unref();
  });
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(calls).toEqual(['soon', 'a+b', 'tick 1', 'tick 2', 'tick 3']);
});

test('does what is next before a timer, however late it is', async () => {
  const calls: string[] = [];
  setTimeout(() => calls.push('timer'), 1);
  const until = Date.now() + 5;
  while (Date.now() < until);
  setImmediate(() => calls.push('next'));
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(calls).toEqual(['next', 'timer']);
});
