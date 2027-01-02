import { mkdirSync, writeFileSync } from 'node:fs';
import { test } from '@playwright/test';

test('list/one', ({}, { project }) => {
  mkdirSync(project.outputDir, { recursive: true });
  writeFileSync(`${project.outputDir}/one.txt`, 'ran');
});
