import { expect, test } from '@playwright/test';

const START = new Date('2024-02-02T08:00:00Z');

test('timers run when the clock is moved', async ({ page }) => {
  await page.clock.install({ time: START });
  await page.setContent('<b></b>');
  await page.clock.pauseAt(new Date('2024-02-02T09:00:00Z'));
  await page.evaluate(() => {
    const seen: string[] = ((window as any).seen = []);
    setTimeout((name) => seen.push(name), 1000, 'later');
    setInterval(() => seen.push('tick'), 400);
    setTimeout(() => Promise.resolve().then(() => setTimeout(() => seen.push('nested'), 0)), 500);
    const gone = setTimeout(() => seen.push('gone'), 100);
    clearTimeout(gone);
  });
  await page.clock.runFor(1000);
  expect(await page.evaluate(() => (window as any).seen)).toEqual(['tick', 'nested', 'tick', 'later']);
  await page.clock.fastForward(4000);
  expect(await page.evaluate(() => (window as any).seen.length)).toBe(5);
  expect(await page.evaluate(() => Date.now())).toBe(Date.parse('2024-02-02T09:00:05Z'));
});

test('a fixed time stands still while timers run', async ({ page }) => {
  await page.clock.setFixedTime(START);
  await page.goto('data:text/html,<p id=p></p><script>setTimeout(() => (p.textContent = Date.now()), 20)</script>');
  await expect(page.locator('p')).toHaveText(String(START.getTime()));
  await page.clock.setFixedTime('2024-02-03T08:00:00Z');
  expect(await page.evaluate(() => new Date().toISOString())).toBe('2024-02-03T08:00:00.000Z');
});

test('time goes on from where it was set', async ({ page }) => {
  await page.clock.setSystemTime(START);
  await page.goto('about:blank');
  await page.waitForTimeout(150);
  const passed = (await page.evaluate(() => Date.now())) - START.getTime();
  expect(passed).toBeGreaterThanOrEqual(150);
  expect(passed).toBeLessThan(5000);
});

test('what a page can ask about the time', async ({ page, context }) => {
  await context.clock.install({ time: START });
  await page.goto('about:blank');
  await page.clock.pauseAt('2024-02-02T10:00:00Z');
  const seen = await page.evaluate(() => {
    const before = performance.now();
    return {
      text: typeof Date(),
      made: new Date(2020, 0, 1).getFullYear(),
      is: new Date() instanceof Date,
      utc: Date.UTC(2020, 0),
      parsed: Date.parse('2020-01-01T00:00:00Z'),
      day: new Intl.DateTimeFormat('en-US', { timeZone: 'UTC' }).format(),
      still: performance.now() === before,
    };
  });
  expect(seen).toEqual({
    text: 'string',
    made: 2020,
    is: true,
    utc: 1577836800000,
    parsed: 1577836800000,
    day: '2/2/2024',
    still: true,
  });
  await expect(page.clock.pauseAt('2024-02-02T09:00:00Z')).rejects.toThrow('past');
});

test('frames are drawn by the clock', async ({ page }) => {
  await page.clock.install({ time: 0 });
  await page.setContent('<b></b>');
  await page.clock.pauseAt(1000);
  await page.evaluate(() => {
    let frames = 0;
    const draw = () => {
      (window as any).frames_ = ++frames;
      requestAnimationFrame(draw);
    };
    requestAnimationFrame(draw);
  });
  await page.clock.runFor(160);
  expect(await page.evaluate(() => (window as any).frames_)).toBe(10);
  await page.waitForFunction(() => (window as any).frames_ === 10);
  await page.clock.resume();
  await page.waitForFunction(() => (window as any).frames_ > 12);
});
