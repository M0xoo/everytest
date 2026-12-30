import { chromium, expect, test } from '@playwright/test';
import { lstatSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';

const answer = { contentType: 'text/html', body: '<title>shop</title><h1>Tea</h1>' };
const isLocked = (profile: string) => {
  try {
    return lstatSync(join(profile, 'SingletonLock')).isSymbolicLink();
  } catch {
    return false;
  }
};
const lastWrite = (profile: string) => {
  let last = { at: 0, file: '' };
  for (const file of readdirSync(profile, { recursive: true }) as string[]) {
    try {
      const { mtimeMs } = statSync(join(profile, file));
      if (mtimeMs > last.at) last = { at: mtimeMs, file };
    } catch {}
  }
  return last;
};

for (const headless of [true, false]) {
  test(`kept ${headless ? 'headless' : 'with a window'}`, async ({}, testInfo) => {
    test.setTimeout(150_000);
    const profile = testInfo.outputPath('profile');
    for (let round = 0; round < 6; round++) {
      const context = await chromium.launchPersistentContext(profile, { channel: 'chrome', headless });
      await context.route('**/*', (route) => route.fulfill(answer));
      const page = context.pages()[0] ?? (await context.newPage());
      await page.goto('http://shop.test/');
      const stored = await page.evaluate(() => localStorage.getItem('round'));
      const cookie = (await context.cookies()).find(({ name }) => name === 'round')?.value;
      expect([round, stored, cookie]).toEqual(round ? [round, `${round - 1}`, `${round - 1}`] : [0, null, undefined]);
      await page.evaluate((round) => localStorage.setItem('round', `${round}`), round);
      await context.addCookies([{ name: 'round', value: `${round}`, url: 'http://shop.test', expires: Date.now() / 1000 + 3600 }]);
      await page.setViewportSize({ width: 500, height: 400 });
      const wasLocked = isLocked(profile);
      const start = Date.now();
      let unlocked = 0;
      const looking = setInterval(() => {
        if (!unlocked && !isLocked(profile)) unlocked = Date.now() - start;
      }, 5);
      await context.close();
      const took = Date.now() - start;
      clearInterval(looking);
      const last = lastWrite(profile);
      console.log(`KEPT ${headless ? 'headless' : 'window'} ${round}: closed ${took} ms, locked before ${wasLocked}, unlocked ${unlocked || 'not seen'}, last write ${Math.round(last.at - start)} ${last.file}`);
    }
  });
}
