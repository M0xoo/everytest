import { chromium, test } from '@playwright/test';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

test('holds a browser for the control', async () => {
  test.setTimeout(30000);
  const context = await chromium.launchPersistentContext(mkdtempSync(join(tmpdir(), 'profile-')));
  await new Promise((done) => setTimeout(done, 9000));
  await context.close();
});
