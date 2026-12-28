import { writeFileSync } from 'node:fs';
import { test, expect } from '@playwright/test';

const buffer = (name: string, text: string) => ({ name, mimeType: 'text/plain', buffer: Buffer.from(text) });

test('uploads files', async ({ page }, info) => {
  const path = info.outputPath('note.txt');
  await (await import('node:fs/promises')).mkdir(info.outputDir, { recursive: true });
  writeFileSync(path, 'from disk');
  await page.goto('/files');
  await page.locator('#one').setInputFiles(path);
  await expect(page.locator('#out')).toHaveText('input note.txt:text/plain:from disk;change note.txt:text/plain:from disk;');
  await page.getByText('One').setInputFiles(buffer('b.txt', 'é in memory'));
  await expect(page.locator('#out')).toContainText('change b.txt:text/plain:é in memory;');
  await page.setInputFiles('#many', [buffer('c', '1'), buffer('d', '2')]);
  await expect(page.locator('#out')).toContainText('change c:text/plain:1,d:text/plain:2;');
  await page.locator('#many').setInputFiles([]);
  expect(await page.locator('#many').evaluate((input: any) => input.files.length)).toBe(0);
  await expect(page.locator('#one').setInputFiles([path, path])).rejects.toThrow(/Non-multiple/);
  await expect(page.locator('#one').setInputFiles('/does/not/exist')).rejects.toThrow();
  await expect(page.locator('button').setInputFiles(buffer('a', 'a'))).rejects.toThrow();
});
test('answers a file chooser', async ({ page }, info) => {
  await page.goto('/files');
  const waiting = page.waitForEvent('filechooser');
  await expect(page.getByRole('button')).toHaveCount(3);
  await expect(page.locator('#one')).toHaveAccessibleName('One');
  await expect(page.getByRole('button', { name: 'Choose File' })).toHaveId('many');
  await page.getByRole('button', { name: 'Choose', exact: true }).click();
  const chooser = await waiting;
  expect([chooser.isMultiple(), chooser.page() === page]).toEqual([true, true]);
  await chooser.setFiles([buffer('x.txt', 'chosen')]);
  await expect(page.locator('#out')).toContainText('change x.txt:text/plain:chosen;');
});
