import { existsSync } from 'node:fs';
import { expect, test } from '@playwright/test';

test('list-items/one comes after list/one', ({}, { project }) => {
  expect(existsSync(`${project.outputDir}/one.txt`)).toBe(true);
});
