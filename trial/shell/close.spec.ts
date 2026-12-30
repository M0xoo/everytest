import { chromium, expect, test } from '@playwright/test';
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, lstatSync, mkdtempSync, readdirSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const answer = { contentType: 'text/html', body: '<title>shop</title>' };
const isLocked = (folder: string) => {
  try {
    return lstatSync(join(folder, 'SingletonLock')).isSymbolicLink();
  } catch {
    return false;
  }
};

test('closes', async () => {
  const folder = mkdtempSync(join(tmpdir(), 'profile-'));
  for (let round = 0; round < 2; round++) {
    const context = await chromium.launchPersistentContext(folder, { viewport: { width: 500, height: 400 }, locale: 'de-DE' });
    await context.route('**/*', (route) => route.fulfill(answer));
    const page = await context.newPage();
    await page.goto('http://shop.test/');
    if (round) expect(await page.evaluate(() => localStorage.getItem('cart'))).toBe('lamp');
    await page.evaluate(() => localStorage.setItem('cart', 'lamp'));
    await context.addCookies([{ name: 'seen', value: 'yes', url: 'http://shop.test', expires: Date.now() / 1000 + 3600 }]);
    const wasLocked = isLocked(folder);
    const start = Date.now();
    let unlocked = 0;
    const looking = setInterval(() => (unlocked ||= isLocked(folder) ? 0 : Date.now() - start), 10);
    const late = setTimeout(() => {
      const all = execFileSync('ps', ['-Ao', 'pid=,ppid=,stat=,etime=,command=']).toString().split('\n').filter((line) => line.includes(folder));
      console.log(`LATE after ${Date.now() - start} ms, unlocked ${unlocked}\n${all.map((line) => line.slice(0, 150)).join('\n')}`);
      const main = all.find((line) => !line.includes('--type='));
      if (main) spawn('sample', [main.trim().split(/\s+/)[0], '1', '-file', `/tmp/late-${process.pid}-${start}.txt`], { stdio: 'ignore' });
    }, 1500);
    await context.close();
    const took = Date.now() - start;
    clearInterval(looking);
    clearTimeout(late);
    const last = Math.max(...readdirSync(folder, { recursive: true }).map((file) => (existsSync(join(folder, `${file}`)) ? statSync(join(folder, `${file}`)).mtimeMs : 0)));
    console.log(`CLOSE ${took} ms, locked before ${wasLocked}, unlocked ${unlocked}, last write ${Math.round(last - start)}`);
  }
  rmSync(folder, { recursive: true, force: true });
});
