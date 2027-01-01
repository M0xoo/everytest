import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, rmSync } from 'node:fs';
import { loadavg } from 'node:os';
import { join } from 'node:path';

const REPAIRED = 'adds an item';
const NOTES = '/tmp/bench-shopping'; // where the app writes down what was done to it
const simctl = (...args) => {
  const { status, stdout, stderr } = spawnSync('xcrun', ['simctl', ...args], { encoding: 'utf8', maxBuffer: 1 << 28 });
  if (status !== 0) throw new Error(`simctl ${args.join(' ')}: ${stderr}`);
  return stdout.trim();
};
let server;
let phone;

export default {
  platform: 'iphone',
  name: 'iPhone shopping list',
  tests: ['adds an item', 'keeps an item after a restart', 'marks an item as urgent', 'scrolls to what is further down', 'comes back from a screen'],
  copies: 40,
  repaired: REPAIRED,
  reset: () => rmSync(NOTES, { force: true }),
  look: (folder) => existsSync(NOTES) && copyFileSync(NOTES, join(folder, 'notes')),
  /** What the app stored, what it still had after a restart, and which screens were opened and closed. */
  effect: (lines) => lines('notes'),
  atOnce: [1], // there is one phone
  isHeldByOne: true,
  async prepare({ work, source, tools, must }) {
    const app = join(work, 'Shopping.app');
    mkdirSync(app);
    must('xcrun', ['-sdk', 'iphonesimulator', 'swiftc', '-parse-as-library', '-O', '-target', 'arm64-apple-ios17.0-simulator', 'Shopping.swift', '-o', join(app, 'Shopping')], join(source, 'app'));
    copyFileSync(join(source, 'app/Info.plist'), join(app, 'Info.plist'));
    must('codesign', ['--force', '--sign', '-', app], work);
    phone = simctl('create', 'bench', 'com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro');
    simctl('bootstatus', phone, '-b');
    // A new simulator keeps the Mac busy for minutes, which both tools would pay for.
    for (let i = 0; i < 90 && loadavg()[0] > 6; i++) spawnSync('sleep', ['10']);
    console.log(`the Mac has a load of ${loadavg()[0].toFixed(1)}`);
    const [runtime] = Object.entries(JSON.parse(simctl('list', '-j', 'devices')).devices).find(([, phones]) => phones.some(({ udid }) => udid === phone));
    const env = { APP: app, UDID: phone, IOS: /iOS-([\d-]+)$/.exec(runtime)[1].replaceAll('-', '.') };

    const appium = tools.find(({ name }) => name === 'Appium');
    if (!appium) return env;
    Object.assign(env, {
      APPIUM_HOME: join(appium.at, 'home'), APPIUM: join(appium.at, 'node_modules/.bin/appium'),
      WDA: join(work, 'agent/WebDriverAgentRunner-Runner.app'),
    });
    const inAppium = (...args) => must(env.APPIUM, ['driver', ...args], appium.at, { ...process.env, ...env });
    inAppium('install', '--source=npm', 'appium-xcuitest-driver@13.16.1');
    inAppium('run', 'xcuitest', 'download-wda', '--', '--kind=sim', '--platform=iOS', `--outdir=${join(work, 'agent')}`);
    // Who writes tests keeps a server running, which is what later runs use.
    server = spawn(env.APPIUM, ['--port', '4723', '--log-level', 'error'], { env: { ...process.env, ...env }, stdio: 'inherit' });
    return env;
  },
  end() {
    server?.kill();
    if (phone) simctl('delete', phone);
  },
  tools: [
    {
      name: 'EveryTest',
      folder: 'everytest',
      repeat: { files: /\.spec\.ts$/ },
      edit: { file: 'shopping.spec.ts', right: "getByText('Milk', ", wrong: "getByText('Cheese', " },
      run: ({ everytest, report, warm, only }) => ({
        command: [everytest, 'check', ...(warm ? [] : ['--no-session']), '--reporter', 'list,junit', ...(only ? ['-g', REPAIRED] : [])],
        env: { PLAYWRIGHT_JUNIT_OUTPUT_FILE: join(report, 'report.xml') },
      }),
    },
    {
      name: 'Appium',
      version: '4.1.0',
      how: 'XCUITest driver 13.16.1 with its ready-made agent, no waiting for idle, Mocha, one session for all tests; its server and agent kept running for later runs',
      folder: 'appium',
      hasWarmRuns: true,
      repeat: { files: /\.test\.js$/ },
      edit: { file: 'test/shopping.test.js', right: "called('Milk')", wrong: "called('Cheese')" },
      run: ({ at, report, warm, only }) => ({
        command: [join(at, 'node_modules/.bin/mocha'), '--reporter', 'xunit', '--reporter-option', `output=${join(report, 'report.xml')}`,
          ...(only ? ['test/shopping.test.js'] : ['test/*.test.js']), ...(only ? ['-g', REPAIRED] : [])],
        env: { WARM: warm ? '1' : '' },
      }),
    },
  ],
};
