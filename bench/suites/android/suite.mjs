import { spawn, spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

const REPAIRED = 'scrolls to what is further down';
const adb = (...args) => spawnSync('adb', args, { encoding: 'utf8', maxBuffer: 1 << 28 }).stdout;
let server;

export default {
  platform: 'android',
  name: 'Android settings',
  tests: ['shows the settings', 'scrolls to what is further down', 'searches', 'comes back from a screen', 'finds a switch'],
  copies: 40,
  repaired: REPAIRED,
  /** The phone's own log starts empty and has room for a long run, so that it has what one run did, and all of it. */
  reset: () => ['-G16M', '-c'].forEach((option) => adb('logcat', '-b', 'events', option)),
  look: (folder) => writeFileSync(join(folder, 'log'), adb('logcat', '-b', 'events', '-d', '-v', 'brief', '-s', 'wm_create_activity', 'wm_finish_activity', 'wm_activity_launch_time')),
  /** How long the settings took to open their screens: Android times that itself, whoever asked for it. */
  app: (lines) => lines('log').reduce((sum, line) => sum + Number(/wm_activity_launch_time.*com\.android\.settings\S*,(\d+)\]/.exec(line)?.[1] ?? 0), 0) / 1000,
  /** Which screens of the settings the phone opened, and which it closed because of Back. The first one opens as often as a tool starts the app. */
  effect: (lines) => lines('log').flatMap((line) => {
    const screen = /com\.android\.settings[\w.]*\/[\w.$]+/.exec(line)?.[0];
    if (!screen || /\/(com\.android\.settings)?\.(Settings|homepage\.\w+)$/.test(screen)) return [];
    if (line.includes('wm_create_activity')) return [`opened ${screen}`];
    return line.includes('app-request') ? [`closed ${screen}`] : [];
  }),
  atOnce: [1], // there is one phone
  isHeldByOne: true,
  /** Appium's helper keeps the phone if Appium was stopped before it was done. */
  free: () => ['io.appium.uiautomator2.server', 'io.appium.uiautomator2.server.test'].forEach((name) => adb('shell', 'am', 'force-stop', name)),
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
      repeat: { files: /\.spec\.ts$/ },
      edit: { file: 'settings.spec.ts', right: "'Date & time'", wrong: "'Date & place'" },
      run: ({ everytest, report, warm, only }) => ({
        command: [everytest, 'check', ...(warm ? [] : ['--no-session']), '--reporter', 'list,junit', ...(only ? ['-g', REPAIRED] : [])],
        env: { PLAYWRIGHT_JUNIT_OUTPUT_FILE: join(report, 'report.xml') },
      }),
    },
    {
      name: 'Appium',
      version: '4.1.0',
      how: 'UiAutomator2 driver 10.13.0, no waiting for idle, Mocha, one session for all tests, its server kept running for later runs',
      folder: 'appium',
      hasWarmRuns: true,
      repeat: { files: /\.test\.js$/ },
      edit: { file: 'test/settings.test.js', right: "'Date & time'", wrong: "'Date & place'" },
      run: ({ at, report, warm, only }) => ({
        command: [join(at, 'node_modules/.bin/mocha'), '--reporter', 'xunit', '--reporter-option', `output=${join(report, 'report.xml')}`,
          ...(only ? ['test/settings.test.js'] : ['test/*.test.js']), ...(only ? ['-g', REPAIRED] : [])],
        env: { WARM: warm ? '1' : '' },
      }),
    },
  ],
};
