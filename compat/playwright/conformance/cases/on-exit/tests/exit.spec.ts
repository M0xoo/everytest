import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';

const place = (folder: string, name: string) => {
  mkdirSync(folder, { recursive: true });
  return join(folder, name);
};

test('leaves its worker with work to do', ({}, { project }) => {
  const forgotten = () => writeFileSync(place(project.outputDir, 'forgotten'), '');
  expect(process.on('exit', forgotten)).toBe(process);
  process.once('exit', (code) => writeFileSync(place(project.outputDir, 'left'), `with ${code}`));
  process.off('exit', forgotten);
  expect(existsSync(place(project.outputDir, 'left'))).toBe(false);
  throw new Error('so that the next test gets another worker');
});

test('finds what the other worker did as it ended', async ({}, { project }) => {
  await expect.poll(() => existsSync(place(project.outputDir, 'left'))).toBe(true);
  expect(readFileSync(place(project.outputDir, 'left'), 'utf8')).toMatch(/^with \d$/);
  expect(existsSync(place(project.outputDir, 'forgotten'))).toBe(false);
});
