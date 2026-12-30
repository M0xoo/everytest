import { spawn } from 'node:child_process';
import { subscribe } from 'node:diagnostics_channel';
import { appendFileSync } from 'node:fs';
import { remote } from 'webdriverio';

const isWarm = Boolean(process.env.WARM);
const port = Number(process.env.PORT ?? (isWarm ? 4723 : 4725));
const [program, ...options] = process.env.SERVER ? JSON.parse(process.env.SERVER) : [process.env.APPIUM];
let server;
const began = performance.timeOrigin;
const say = (what) => process.env.TRACE && appendFileSync(process.env.TRACE, `${JSON.stringify({ run: began, who: process.env.SERVER ? 'EveryTest' : 'Appium', warm: isWarm, at: performance.now(), ...what })}\n`);
const asked = new Map();
subscribe('undici:request:create', ({ request }) => asked.set(request, performance.now()));
subscribe('undici:request:trailers', ({ request }) => {
  const path = request.path.replace(/session\/[^/]*/, 'session/S').replace(/element\/[^/]*/, 'element/E');
  say({ url: `${request.method} ${path}`, body: String(request.body ?? '').slice(0, 160), takes: performance.now() - asked.get(request) });
});
say({ mark: 'loaded' });
export let driver;

async function answers() {
  return fetch(`http://127.0.0.1:${port}/status`).then(({ ok }) => ok, () => false);
}

// Outside of any describe(): once for all files.
before(async () => {
  if (!isWarm) server = spawn(program, [...options, '--port', String(port), '--log-level', 'error'], { stdio: 'inherit' });
  while (!(await answers())) await new Promise((done) => setTimeout(done, 50));
  driver = await remote({
    hostname: '127.0.0.1',
    port,
    logLevel: 'error',
    waitforTimeout: 20_000,
    waitforInterval: 50,
    capabilities: {
      platformName: 'Android',
      'appium:automationName': 'UiAutomator2',
      'appium:appPackage': 'com.android.settings',
      'appium:appActivity': '.Settings',
      'appium:noReset': true,
      // The tests wait for what they need themselves.
      ...(!process.env.IDLE && { 'appium:settings[waitForIdleTimeout]': 0 }),
      // Both are what its docs name to start faster on a device that was used before.
      'appium:skipDeviceInitialization': isWarm,
      'appium:skipServerInstallation': isWarm,
    },
  });
});
beforeEach(function () { say({ mark: this.currentTest?.title }); });
beforeEach(() => driver.execute('mobile: startActivity', { intent: 'com.android.settings/.Settings', stop: true }));
after(async () => {
  await driver?.deleteSession();
  say({ mark: 'ended' });
  server?.kill();
  process.on('exit', () => say({ mark: 'exit' }));
});

const ui = (selector) => driver.$(`android=${selector}`);
export const text = (shown) => ui(`new UiSelector().text("${shown}")`);
export const textStarting = (shown) => ui(`new UiSelector().textStartsWith("${shown}")`);
export const searchField = () => ui('new UiSelector().classNameMatches("android.widget.(EditText|AutoCompleteTextView)")');
/** What its docs name instead of UiScrollable, which pulls the notifications over the app when it first goes back to the top. */
export async function scrolledTo(shown) {
  // The app may replace its list while it starts: a scroll of the old one fails, or the new one is at its top again.
  return driver.waitUntil(async () => {
    await driver.execute('mobile: scroll', { strategy: '-android predicate string', selector: `text == "${shown}"` });
    const found = await text(shown);
    return !found.error && found;
  });
}
export const aSwitch = () => ui('new UiSelector().checkable(true)');
