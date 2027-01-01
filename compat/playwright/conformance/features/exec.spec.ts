import { expect, test } from '@playwright/test';
import { execSync, spawn } from 'child_process';
import { EOL } from 'os';
test('exec', async () => {
  expect(execSync('echo hi').toString()).toBe(`hi${EOL}`);
  const c = spawn('node', ['-p', '"yo"']);
  let o = '';
  c.stdout.on('data', (d) => (o += d));
  await new Promise((ok) => c.on('close', ok));
  expect(o).toBe('yo\n');
});
