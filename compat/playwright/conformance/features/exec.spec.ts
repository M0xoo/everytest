import { expect, test } from '@playwright/test';
import { execSync, spawn } from 'child_process';
test('exec', async () => {
  expect(execSync('echo hi').toString()).toBe('hi\n');
  const c = spawn('echo', ['yo']);
  let o = '';
  c.stdout.on('data', (d) => (o += d));
  await new Promise((ok) => c.on('close', ok));
  expect(o).toBe('yo\n');
});
