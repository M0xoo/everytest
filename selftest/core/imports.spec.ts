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
