import { readFileSync, writeFileSync } from 'node:fs';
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
  expect(await chooser.element().getAttribute('id')).toBe('many');
  await chooser.setFiles([buffer('x.txt', 'chosen')]);
  await expect(page.locator('#out')).toContainText('change x.txt:text/plain:chosen;');
});
test('reads numbers of any length from a buffer', () => {
  const bytes = Buffer.from([0x1a, 0x45, 0xdf, 0xa3, 0xfe, 0xff, 0x01]);
  expect([1, 2, 3, 4, 5, 6].map((length) => bytes.readUIntBE(0, length))).toEqual([26, 6725, 1721823, 440786851, 112841434110, 28887407132415]);
  expect([bytes.readUIntLE(1, 3), bytes.readIntLE(1, 3), bytes.readIntBE(4, 2), bytes.readIntBE(5, 2)]).toEqual([10739525, -6037691, -257, -255]);
  expect(() => bytes.readUIntBE(5, 3)).toThrow(RangeError);
  expect(() => bytes.readUIntBE(0, 7)).toThrow(RangeError);
});
test('counts the bits before the first one that is set', () => {
  expect([0, 1, 0x42, 0x80000000, 2 ** 32, -1, 3.9, NaN, '16'].map((number: any) => Math.clz32(number))).toEqual([32, 31, 25, 0, 32, 0, 30, 32, 27]);
});

test('a page can read a file whose path goes up', async ({ page }) => {
  await page.goto('/files');
  await page.locator('#one').setInputFiles('tests/../package.json');
  expect(await page.locator('#one').evaluate((input: HTMLInputElement) => input.files![0].text())).toBe(readFileSync('package.json', 'utf8'));
});
