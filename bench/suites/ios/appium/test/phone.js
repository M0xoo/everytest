import { spawn, spawnSync } from 'node:child_process';
import { remote } from 'webdriverio';

const { APP, UDID, IOS, WDA } = process.env;
const isWarm = Boolean(process.env.WARM);
const port = isWarm ? 4723 : 4725;
const app = { bundleId: 'org.everytest.bench' };
let server;
export let driver;

const answers = (port) => fetch(`http://127.0.0.1:${port}/status`).then(({ ok }) => ok, () => false);
async function answered(port) {
  while (!(await answers(port))) await new Promise((done) => setTimeout(done, 50));
}

// Outside of any describe(): once for all files.
before(async () => {
  if (!isWarm) server = spawn(process.env.APPIUM, ['--port', String(port), '--log-level', 'error'], { stdio: 'inherit' });
  // Its docs name an agent that goes on running as the fastest way to begin a session.
  else if (!(await answers(8100))) {
    spawnSync('xcrun', ['simctl', 'install', UDID, WDA]);
    spawnSync('xcrun', ['simctl', 'launch', '--terminate-running-process', UDID, 'com.facebook.WebDriverAgentRunner.xctrunner'], { env: { ...process.env, SIMCTL_CHILD_USE_PORT: '8100' } });
    await answered(8100);
  }
  await answered(port);
  driver = await remote({
    hostname: '127.0.0.1',
    port,
    logLevel: 'error',
    waitforTimeout: 20_000,
    waitforInterval: 50,
    capabilities: {
      platformName: 'iOS',
      'appium:automationName': 'XCUITest',
      'appium:udid': UDID,
      'appium:platformVersion': IOS,
      'appium:app': APP,
      'appium:noReset': true,
      // It would wait until nothing moves, before and after every step; the tests wait for what they need.
      'appium:waitForIdleTimeout': 0,
      'appium:settings[animationCoolOffTimeout]': 0,
      ...(isWarm
        ? { 'appium:webDriverAgentUrl': 'http://127.0.0.1:8100' }
        : { 'appium:usePreinstalledWDA': true, 'appium:prebuiltWDAPath': WDA }),
    },
  });
});
beforeEach(async () => {
  await driver.execute('mobile: clearApp', app);
  await driver.execute('mobile: launchApp', app);
});
after(async () => {
  await driver?.deleteSession();
  server?.kill();
});

export async function restart() {
  await driver.execute('mobile: terminateApp', app);
  await driver.execute('mobile: launchApp', app);
}
export const called = (name) => driver.$(`~${name}`);
export const field = () => driver.$('-ios class chain:**/XCUIElementTypeTextField');
