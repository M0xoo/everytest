import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';

const isRunning = (id: number) => {
  try {
    return process.kill(id, 0);
  } catch {
    return false;
  }
};

/** Only one worker builds, and the others wait for it. */
async function build(folder: string) {
  mkdirSync(folder, { recursive: true });
  const [lock, result] = [join(folder, 'lock'), join(folder, 'result')];
  while (!existsSync(result)) {
    if (existsSync(lock) && isRunning(Number(readFileSync(lock, 'utf8')))) {
      await new Promise((resolve) => setTimeout(resolve, 50));
      continue;
    }
    writeFileSync(lock, String(process.pid));
    const release = () => rmSync(lock, { force: true });
    process.once('exit', release);
    writeFileSync(result, 'built');
    release();
    process.off('exit', release);
  }
  return result;
}

test('builds once', async ({}, testInfo) => {
  const result = await build(join(testInfo.project.outputDir, 'builds'));
  expect(existsSync(result)).toBe(true);
});
