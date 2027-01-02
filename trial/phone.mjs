import { createRequire } from 'node:module';
const { webkit } = createRequire(`${process.cwd()}/`)('@playwright/test');
const browser = await webkit.launch();
const pages = {
  none: '<title>t</title><p>a</p>',
  device: '<meta name=viewport content="width=device-width, initial-scale=1"><p>a</p>',
  wide: '<meta name=viewport content="width=600"><p>a</p>',
  overflowing: '<meta name=viewport content="width=device-width"><div style="width:900px;height:9px">a</div>',
};
for (const isMobile of [false, true]) for (const viewport of [{ width: 390, height: 664 }, { width: 750, height: 342 }]) {
  const context = await browser.newContext({ viewport, isMobile, hasTouch: isMobile, deviceScaleFactor: 2 });
  const page = await context.newPage();
  for (const [name, html] of Object.entries(pages)) {
    await page.setContent(html);
    const seen = await page.evaluate(() => ({
      inner: [innerWidth, innerHeight], outer: [outerWidth, outerHeight], client: document.documentElement.clientWidth,
      scroll: document.documentElement.scrollWidth, body: document.body.clientWidth, visual: [visualViewport.width, visualViewport.scale],
      orientation: globalThis.orientation, screen: globalThis.screen?.orientation?.type, size: [screen.width, screen.height],
      media: ['(hover: hover)', '(pointer: coarse)', '(any-pointer: fine)', '(orientation: portrait)', '(width: 390px)'].map((asked) => matchMedia(asked).matches),
      has: ['Notification', 'PushManager', 'ontouchstart', 'TouchEvent', 'onorientationchange'].filter((name) => name in window),
      full: document.fullscreenEnabled, lock: 'requestPointerLock' in document.body, touches: navigator.maxTouchPoints,
      date: Object.assign(document.createElement('input'), { type: 'month' }).type,
      bar: innerWidth - document.documentElement.clientWidth,
    }));
    const picture = await page.screenshot();
    const whole = await page.screenshot({ fullPage: true });
    console.log(`phone ${isMobile} ${viewport.width} ${name}: ${JSON.stringify(seen)} ${[picture, whole].map((data) => `${data.readUInt32BE(16)}x${data.readUInt32BE(20)}`)}`);
  }
  await context.close();
}
await browser.close();
