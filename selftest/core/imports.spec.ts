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

test('a class can extend one from a helper that needs Node, whatever file comes first', async ({ project }) => {
  project.write({
    'everytest.config.ts': 'export default { workers: 1 };',
    'plugin.ts': `import { gzipSync } from 'node:zlib';
export class Plugin {
  ask(what: string) { return gzipSync(what)[0]; }
}`,
    'store.ts': `import { Plugin } from './plugin';
export class Store extends Plugin {
  read = () => this.ask('read');
}`,
    'a.spec.ts': `import { expect, test } from 'everytest';
import { Plugin } from './plugin';
class Own extends Plugin {
  twice() { return this.ask('a') * 2; }
}
test('a', () => expect(new Own().twice()).toBe(62));`,
    'b.spec.ts': `import { expect, test } from 'everytest';
import { Store } from './store';
test('b', () => expect(new Store().read()).toBe(31));`,
  });
  for (const files of [['a.spec.ts', 'b.spec.ts'], ['b.spec.ts', 'a.spec.ts'], ['a.spec.ts'], ['b.spec.ts']]) {
    const { exitCode, said } = await project.check(...files);
    expect(exitCode, `${files}: ${said}`).toBe(0);
  }
});
