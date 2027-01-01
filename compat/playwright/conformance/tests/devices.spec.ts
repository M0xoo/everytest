import { devices, expect, test } from '@playwright/test';

const NAMES = ['Desktop Chrome', 'Desktop Edge', 'Pixel 7', 'Pixel 7 landscape', 'iPhone 13', 'iPad Pro 11', 'Galaxy S5', 'Desktop Safari'];

for (const name of NAMES) {
  test(`looks like ${name}`, async ({ browser }) => {
    const { defaultBrowserType, ...device } = devices[name];
    const context = await browser.newContext(device);
    const page = await context.newPage();
    await page.goto('/form');
    const seen = await page.evaluate(async () => {
      const data = (navigator as any).userAgentData;
      return {
        agent: navigator.userAgent, size: [innerWidth, innerHeight], screen: [screen.width, screen.height], scale: devicePixelRatio,
        touch: 'ontouchstart' in window,
        platform: data && [data.platform, data.mobile, await data.getHighEntropyValues(['platformVersion', 'architecture', 'model'])],
      };
    });
    expect(seen.agent).toBe(device.userAgent);
    expect(seen.scale).toBe(device.deviceScaleFactor);
    expect(seen.touch).toBe(device.hasTouch);
    const system = /Android|iPhone|iPad/.exec(name === 'Galaxy S5' ? 'Android' : device.userAgent!)?.[0];
    const phone = system === 'Android' ? 'Android' : 'iOS';
    expect(seen.platform[0]).toBe(system ? phone : name === 'Desktop Safari' ? 'macOS' : 'Windows');
    expect(seen.platform[1]).toBe(device.isMobile);
    expect(seen.platform[2]).toMatchObject({ architecture: system ? 'arm' : 'x86', model: '' });
    await page.setViewportSize({ width: 500, height: 400 });
    expect(await page.evaluate(() => [devicePixelRatio, screen.width])).toEqual([device.deviceScaleFactor, 500]);
    await context.close();
  });
}

test('knows nothing of a device that does not exist', () => {
  expect(devices['Dekstop Chrome']).toBeUndefined();
});
