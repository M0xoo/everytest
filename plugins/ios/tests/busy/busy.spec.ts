// An app that is busy can miss a quick finger or a key. Often enough to see it, on a Mac that has other things to do.
import { spawn, type ChildProcess } from 'node:child_process';
import { test, expect } from 'everytest';

let others: ChildProcess[] = [];

// Only once the app runs: a new simulator that boots on a busy Mac can hang for minutes.
test.beforeEach(({ ios: _ }) => {
  others = Array.from({ length: 8 }, () => spawn('yes', { stdio: 'ignore' }));
});
test.afterEach(() => others.forEach((other) => other.kill()));

test('no tap right after a start is lost', async ({ ios }) => {
  const urgent = ios.getByRole('switch', { name: 'Urgent' });
  const lost: number[] = [];
  for (let start = 1; start <= 20; start++) {
    await ios.launch();
    await urgent.tap();
    try {
      await expect(urgent).toBeChecked({ timeout: 3_000 });
    } catch {
      lost.push(start);
    }
  }
  expect(lost).toEqual([]);
});

test('what was typed is replaced, not added to, and goes when it is cleared', async ({ ios }) => {
  const field = ios.getByPlaceholder('What to buy');
  const wrong: string[] = [];
  await field.tap();
  for (let time = 1; time <= 10; time++) {
    await field.type('camera');
    await ios.eraseText(3);
    try {
      await expect(field).toHaveValue('cam', { timeout: 3_000 });
    } catch {
      wrong.push(`${time}: ${await field.textContent()}`);
    }
    await field.clear();
    try {
      await expect(field).toHaveValue('', { timeout: 3_000 });
    } catch {
      wrong.push(`${time}, cleared: ${await field.textContent()}`);
      await field.clear();
    }
  }
  expect(wrong).toEqual([]);
});

test('an empty field gets what is filled in, and nothing else', async ({ ios }) => {
  const field = ios.getByPlaceholder('What to buy');
  const wrong: string[] = [];
  for (let start = 1; start <= 20; start++) {
    await ios.launch();
    await field.fill('Bread');
    try {
      await expect(field).toHaveValue('Bread', { timeout: 3_000 });
    } catch {
      wrong.push(`${start}: ${await field.textContent()}`);
    }
  }
  expect(wrong).toEqual([]);
});
