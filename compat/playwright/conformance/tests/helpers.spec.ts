import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { expect, test } from '@playwright/test';
import { shelfOf, textIn, timesRead } from './support/archive';
import * as store from './support/store';
import { Account, createUser, digest, LIMITS, settings } from './support/store';

test('calls functions of the project', async ({ page }) => {
  await page.goto('/form');
  expect(digest('everytest')).toHaveLength(8);
  const user = await createUser('Ada');
  expect(user).toEqual({ name: 'Ada', joined: new Date(0) });
  expect(await Promise.all(['a', 'b'].map((name) => createUser(name)))).toHaveLength(2);
  expect(randomUUID()).toMatch(/^[0-9a-f-]{36}$/);
});

test('sees what helpers change, and the other way round', async () => {
  const before = settings.visits;
  await createUser('Grace');
  expect(settings.visits).toBe(before + 1);
  settings.visits = 40;
  settings.tags.push('b');
  await createUser('Grace');
  expect(settings).toEqual({ visits: 41, tags: ['a', 'b'] });
  expect(LIMITS.map((limit) => limit * 2)).toEqual([2, 4, 6]);
});

test('keeps things that are more than data', async () => {
  const account = new Account('Ada');
  account.deposit(20).deposit(3);
  expect(account.balance).toBe(23);
  expect(`${account}`).toBe('Ada: 23');
  account.owner = 'Grace';
  expect(account.owner).toBe('Grace');
  expect(account).toBe(account);
});

test('asks a proxy with methods instead of copying it', async () => {
  const { users } = store.client;
  expect(users.size).toBe(0);
  users.add('Ada');
  expect(users.size).toBe(1);
  expect(store.client.users.size).toBe(1);
});

test('lets work go on while something else happens', async () => {
  const letter = store.nextLetter();
  store.sendLetter('hello');
  expect(await letter).toBe('hello');
});

test('leaves alone what a module exports and nobody imports', () => {
  expect(shelfOf('Ada')).toHaveLength(2);
  expect(shelfOf('Grace')).toHaveLength(2);
  expect(timesRead()).toBe(0);
});

test('hands asynchronous functions over', async () => {
  const seen: string[] = [];
  const total = await store.each(['a', 'bb'], async (name) => {
    seen.push(name);
    return name.length;
  });
  expect(total).toBe(3);
  expect(seen).toEqual(['a', 'bb']);
});

test('shares the environment', async () => {
  process.env.FROM_TEST = 'one';
  expect(store.fromEnvironment()).toBe('one');
  store.remember('two');
  expect(process.env.FROM_HELPER).toBe('two');
});

test('catches errors of helpers', async () => {
  await expect(store.fails()).rejects.toThrow('out of users');
  let caught = '';
  try {
    await store.fails();
  } catch (error) {
    caught = `${(error as Error).name}: ${(error as Error).message.split('\n')[0]}`;
  }
  expect(caught).toBe('RangeError: out of users');
});

test('fails when a helper does', async () => {
  await store.fails();
});

test('uses the classes of Node', async () => {
  const address = new URL('/a?b=1', 'http://example.test');
  address.searchParams.set('b', '2');
  expect(address.href).toBe('http://example.test/a?b=2');
  expect(Buffer.from('abc').toString('base64')).toBe('YWJj');
  const answer = await fetch('http://127.0.0.1:4197/form');
  expect(answer.ok).toBe(true);
  expect(await answer.text()).toContain('<');
});

test('lets a call go on while the test does something else', async ({ page }) => {
  await page.goto('/');
  const waiting = page.locator('#late').click();
  await expect(page.getByRole('heading')).toBeVisible();
  await waiting;
});
test('ends a process that it started', async () => {
  test.skip(process.platform === 'win32', 'there are no groups of processes');
  const child = spawn('sleep 30', { shell: true, detached: true, stdio: 'ignore' });
  const signal = new Promise((resolve) => child.on('exit', (_, name) => resolve(name)));
  expect(process.kill(child.pid!, 0)).toBe(true);
  process.kill(-child.pid!, 'SIGTERM');
  expect(await signal).toBe('SIGTERM');
  let code = '';
  try {
    process.kill(child.pid!, 0);
  } catch (error) {
    code = (error as NodeJS.ErrnoException).code!;
  }
  expect(code).toBe('ESRCH');
});

test('fails: a call nobody waits for', async ({ page }) => {
  await page.goto('/');
  page.locator('#nowhere').click({ timeout: 100 });
  await page.waitForTimeout(400);
});

test('gives a helper the memory behind a buffer', async () => {
  const bytes = Buffer.alloc(5, 'hello');
  expect(await textIn({ arrayBuffer: async () => bytes.buffer as ArrayBuffer })).toBe('ArrayBuffer hello');
});
