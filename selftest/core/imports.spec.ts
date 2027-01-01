// What `@playwright/test` exports is the same thing for every file, however a file gets to it.
import { expect, test } from '../project';

test('all files share the devices', async ({ project }) => {
  project.write({
    'everytest.config.ts': 'export default {};',
    'direct.ts': "import { devices } from '@playwright/test';\nexport const direct = devices;",
    'passed-on.ts': "export * from '@playwright/test';",
    'a.spec.ts': `import { direct } from './direct';
import * as all from '@playwright/test';
import { devices, expect, test } from './passed-on';
test('has them', ({ playwright }) => {
  expect(devices['iPhone 13'].isMobile).toBe(true);
  expect(direct === devices).toBe(true);
  expect(all.devices === devices).toBe(true);
  expect(playwright.devices === devices).toBe(true);
  expect(Object.keys(all)).toContain('devices');
});`,
  });
  const { exitCode, said } = await project.check();
  expect(exitCode, said).toBe(0);
});

test('a helper that knows the types of everytest gets the page, also when it needs Node', async ({ project }) => {
  project.write({
    'everytest.config.ts': 'export default {};',
    'helper.ts': `import { gzipSync } from 'node:zlib';
import type { Page } from 'everytest';
export const packed = async (page: Page) => gzipSync(await page.title())[0];`,
    'a.spec.ts': `import { expect, test } from 'everytest';
import { packed } from './helper';
test('packs its title', async ({ page }) => {
  await page.setContent('<title>Shop</title>');
  expect(await packed(page)).toBe(31);
});`,
  });
  const { exitCode, said } = await project.check();
  expect(exitCode, said).toBe(0);
});
