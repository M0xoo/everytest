// What tests do on somebody's phone, and what they leave behind there. An emulator that adb reaches over the network is a real
// device for EveryTest: it is only used when it is named, and it is left as it was.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { type Project, everytest, expect, test as base } from '../project';

const address = process.env.EVERYTEST_ANDROID_DEVICE;
const adb = join(process.env.ANDROID_HOME ?? '', 'platform-tools/adb');
const APP = 'org.example.address';
const PICTURE = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

const test = base.extend<{ phone: Phone }>({
  phone: async ({ project }, use) => {
    const apk = join(process.env.RUNNER_TEMP ?? '/tmp', 'everytest-address');
    mkdirSync(apk, { recursive: true });
    const built = await project.run(['sh', '-c', `[ -e ${apk}/address.apk ] || ${join(import.meta.dirname, 'app/build.sh')} ${apk}`]);
    if (built.exitCode) throw new Error(built.said);
    const phone = new Phone(project, `${apk}/address.apk`);
    if (await phone.isVirtual()) {
      await phone.shell('settings put global window_animation_scale 0.5; settings delete global hide_error_dialogs; cmd uimode night no');
    }
    await use(phone);
    await phone.shell(`pm uninstall ${APP}`);
  },
});

class Phone {
  constructor(private project: Project, readonly apk: string) {}

  async shell(command: string) {
    return (await this.project.run([adb, '-s', address!, 'shell', command])).stdout;
  }

  /** Whether it is nobody's, and may be changed by more than EveryTest. */
  async isVirtual() {
    return (await this.shell('getprop ro.boot.qemu')).trim() === '1';
  }

  /** All that a test could have changed. */
  async state() {
    const settings = 'for name in global system secure; do settings list $name; done | grep -v -E "^(boot_count|.*time|.*_ms|.*token.*)="';
    return (await this.shell(`${settings}; cmd uimode night; pm list packages | sort; ls -A /data/local/tmp; ls /sdcard/Pictures`)) + (await this.ports());
  }

  async ports() {
    return (await this.project.run([adb, '-s', address!, 'reverse', '--list'])).stdout;
  }

  /** The state once it is `wanted`, or as it still is after a while. */
  async settled(wanted: string) {
    const end = Date.now() + 30_000;
    for (;;) {
      const state = await this.state();
      if (state === wanted || Date.now() > end) return state;
      await new Promise((resolve) => setTimeout(resolve, 500));
    }
  }

  write(options: object, body: string, use: object = {}) {
    const all = JSON.stringify({ serial: address, ...options });
    writeFileSync(this.project.at("it's mine.png"), Buffer.from(PICTURE, 'base64'));
    this.project.write({
      'everytest.config.ts': `export default { timeout: 90_000, expect: { timeout: 20_000 }, use: { ...${JSON.stringify(use)}, androidOptions: ${all} } };\n`,
      'a.spec.ts': `import { test, expect } from 'everytest';\ntest('one', async ({ android }) => {\n${body}\n});\n`,
    });
  }
}

test.describe.configure({ mode: 'default' });
test.skip(!address, 'EVERYTEST_ANDROID_DEVICE has to be an emulator at its address, such as localhost:5555, or a phone that may be used');

const CHANGES = `
  await android.getByRole('textbox').fill('me@studio');
  await android.getByRole('button', { name: 'Save' }).tap();
  await android.launch();
  await expect(android.getByText('Kept: me@studio')).toBeVisible();
  await android.addMedia(["it's mine.png"]);
  expect((await android.shell('ls /sdcard/Pictures')).stdout).toContain("it's mine.png");
  await android.setColorScheme('dark');
  await android.setOrientation('landscape');
  expect(await android.colorScheme()).toBe('dark');`;

test('a run leaves the phone as it was', async ({ project, phone }) => {
  const before = await phone.state();
  phone.write({ app: phone.apk, ports: [18081] }, CHANGES);
  const { exitCode, said } = await project.check();
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
  expect(await phone.settled(before)).toBe(before);
});

test('so does one that is killed', async ({ project, phone }) => {
  const before = await phone.state();
  phone.write({ app: phone.apk, ports: [18082] }, `${CHANGES}\n  await new Promise((resolve) => setTimeout(resolve, 80_000));`, { video: 'on' });
  const isDark = `${adb} -s ${address} shell cmd uimode night | grep -q yes`;
  const kill = `${everytest} check --no-session > run.log 2>&1 & run=$!
    for i in $(seq 160); do ${isDark} && break; sleep 0.5; done
    ${isDark} || { cat run.log; exit 1; }
    ${adb} -s ${address} reverse --list | grep -q 18082 || echo no port
    pkill -9 -P $run; kill -9 $run`;
  const { exitCode, said } = await project.run(['bash', '-c', kill]);
  expect(said).toBe('');
  expect(exitCode).toBe(0);
  expect(await phone.settled(before)).toBe(before);
  expect(await phone.shell('pgrep screenrecord')).toBe('');
});

test('an app that was there keeps what it stored', async ({ project, phone }) => {
  await project.run([adb, '-s', address!, 'install', phone.apk]);
  const keep = (what: string) => phone.shell(`run-as ${APP} sh -c '${what}'`);
  await keep('mkdir -p files && echo mine > files/kept');
  phone.write({ app: phone.apk }, '');
  expect((await project.check()).said).toContain(`${APP} is on ${address} already`);
  phone.write({ package: APP }, '');
  expect((await project.check()).said).toContain('which may not empty it');
  phone.write({ package: APP, keepData: true }, `await android.clearData('${APP}');`);
  expect((await project.check()).said).toContain('which may not empty it');
  phone.write({ package: APP, keepData: true }, "await expect(android.getByText('Kept: nothing')).toBeVisible();");
  expect((await project.check()).said).toContain('1 passed');
  expect((await keep('cat files/kept')).trim()).toBe('mine');
});

test('only the app is read from the log', async ({ project, phone }) => {
  phone.write({ app: phone.apk }, `
    await android.shell('log -t somebody private');
    const logs = await android.logs();
    expect(logs).toContain('started');
    expect(logs).not.toContain('private');`);
  expect((await project.check()).said).toContain('1 passed');
});

test('a test cannot cut its own connection', async ({ project, phone }) => {
  test.skip(!address!.includes(':'), 'the device is not reached over the network');
  phone.write({ app: phone.apk }, 'await android.setOffline();');
  expect((await project.check()).said).toContain('use a cable');
});

test('a phone that sleeps is woken, and sleeps again', async ({ project, phone }) => {
  test.skip(!(await phone.isVirtual()), 'a real phone may have a PIN');
  await phone.shell('input keyevent SLEEP');
  const awake = 'dumpsys power | grep mWakefulness=';
  phone.write({ app: phone.apk }, `expect((await android.shell('${awake}')).stdout).toContain('Awake');\n${CHANGES}`);
  expect((await project.check()).said).toContain('1 passed');
  await expect.poll(() => phone.shell(awake), { timeout: 20_000 }).not.toContain('Awake');
  await phone.shell('input keyevent WAKEUP; wm dismiss-keyguard');
});

test('says that a phone is locked', async ({ project, phone }) => {
  test.skip(!(await phone.isVirtual()), 'nobody gives a real phone another PIN');
  await phone.shell('locksettings set-pin 1234; input keyevent SLEEP; sleep 1; input keyevent WAKEUP');
  phone.write({ app: phone.apk }, '');
  const { said } = await project.check();
  await phone.shell('locksettings clear --old 1234; input keyevent WAKEUP; wm dismiss-keyguard');
  expect(said).toContain(`${address} is locked. Unlock it`);
});
