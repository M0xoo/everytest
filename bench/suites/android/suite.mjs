import { spawn } from 'node:child_process';
import { join } from 'node:path';

const REPAIRED = 'shows the settings';
let server;

export default {
  platform: 'android',
  name: 'Android settings',
  tests: ['shows the settings', 'scrolls to what is further down', 'searches', 'comes back from a screen', 'finds a switch'],
  repaired: REPAIRED,
  atOnce: [1], // there is one phone
  isHeldByOne: true,
  async prepare({ tools, must }) {
    const appium = tools.find(({ name }) => name === 'Appium');
    if (!appium) return {};
    const env = { APPIUM_HOME: join(appium.at, 'home'), APPIUM: join(appium.at, 'node_modules/.bin/appium') };
    must(env.APPIUM, ['driver', 'install', '--source=npm', 'appium-uiautomator2-driver@10.13.0'], appium.at, { ...process.env, ...env });
    // Who writes tests keeps a server running, which is what later runs use.
    server = spawn(env.APPIUM, ['--port', '4723', '--log-level', 'error'], { env: { ...process.env, ...env }, stdio: 'inherit' });
    return env;
  },
  end: () => server?.kill(),
  tools: [
    {
      name: 'EveryTest',
      folder: 'everytest',
      edit: { file: 'settings.spec.ts', right: "'com.android.settings/.Settings'", wrong: "'com.android.settings/.Nowhere'" },
      run: ({ everytest, report, warm, only }) => ({
        command: [everytest, 'check', ...(warm ? [] : ['--no-session']), '--reporter', 'list,junit', ...(only ? ['-g', REPAIRED] : [])],
        env: { PLAYWRIGHT_JUNIT_OUTPUT_FILE: join(report, 'report.xml') },
      }),
    },
    {
      name: 'Appium',
      version: '4.1.0',
      how: 'UiAutomator2 driver 10.13.0, Mocha, one session for all tests, its server kept running for later runs',
      folder: 'appium',
      hasWarmRuns: true,
      edit: { file: 'test/settings.test.js', right: "'.Settings'", wrong: "'.Nowhere'" },
      run: ({ at, report, warm, only }) => ({
        command: [join(at, 'node_modules/.bin/mocha'), '--reporter', 'xunit', '--reporter-option', `output=${join(report, 'report.xml')}`,
          'test/settings.test.js', ...(only ? ['-g', REPAIRED] : [])],
        env: { WARM: warm ? '1' : '' },
      }),
    },
  ],
};
