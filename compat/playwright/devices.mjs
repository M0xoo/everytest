// Device presets, written out for the ones projects commonly name.
const desktop = (defaultBrowserType, extra) => ({ viewport: { width: 1280, height: 720 }, deviceScaleFactor: 1, isMobile: false, hasTouch: false, defaultBrowserType, ...extra });
const phone = (defaultBrowserType, width, height, deviceScaleFactor) => ({ viewport: { width, height }, deviceScaleFactor, isMobile: true, hasTouch: true, defaultBrowserType });

const known = {
  'Desktop Chrome': desktop('chromium'),
  'Desktop Chrome HiDPI': desktop('chromium', { deviceScaleFactor: 2 }),
  'Desktop Edge': desktop('chromium'),
  'Desktop Firefox': desktop('firefox'),
  'Desktop Safari': desktop('webkit', { deviceScaleFactor: 2 }),
  'Pixel 5': phone('chromium', 393, 727, 2.75),
  'Pixel 7': phone('chromium', 412, 839, 2.625),
  'iPhone 12': phone('webkit', 390, 664, 3),
  'iPhone 13': phone('webkit', 390, 664, 3),
  'iPhone 14': phone('webkit', 390, 664, 3),
  'iPad Pro 11': phone('webkit', 834, 1194, 2),
};

export const devices = new Proxy(known, {
  get(target, name) {
    if (typeof name === 'string' && !(name in target)) throw new Error(`the device "${name}" is not known to EveryTest yet`);
    return target[name];
  },
});
