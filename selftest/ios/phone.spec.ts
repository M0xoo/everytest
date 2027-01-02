// Real iPhones, as far as that can be seen without one: a simulator that `bin/xcrun` takes for a phone. The helper is the test
// bundle that Xcode builds and starts on phones. What is left for a real one is the signature, the trust and the tunnel.
import { execFileSync } from 'node:child_process';
import { cpSync } from 'node:fs';
import { join } from 'node:path';
import { type Project, everytest, expect, test as base } from '../project';

const udid = process.env.EVERYTEST_IOS_SIMULATOR;
const example = join(import.meta.dirname, '../../examples/ios');
const APP = 'org.everytest.shopping';

const simctl = (...command: string[]) => execFileSync('/usr/bin/xcrun', ['simctl', ...command], { encoding: 'utf8' });
const apps = () => simctl('listapps', udid!).match(/^ {4}"?[\w.-]+"? =/gm)!.sort().join('\n');
/** What the system was asked to be since then, 1 for light and 2 for dark. A simulator hears it from Xcode's service and stays light. */
const LOG = ['spawn', udid!, 'log', 'show', '--style', 'compact', '--predicate', 'process == "testmanagerd" AND eventMessage BEGINSWITH "Updating appearance mode"'];
const now = () => execFileSync('date', ['+%Y-%m-%d %H:%M:%S'], { encoding: 'utf8' }).trim();
const asked = (since: string) => simctl(...LOG, '--start', since).match(/(?<=mode to: )\d/g) ?? [];

const test = base.extend<{ phone: Project }>({
  phone: async ({ project }, use) => {
    Object.assign(project.env, {
      PATH: `${join(import.meta.dirname, 'bin')}:${process.env.PATH}`,
      PHONE_UDID: udid!,
      PHONE_ASKED: project.at('asked'),
    });
    cpSync(join(example, 'app/build'), project.at('app/build'), { recursive: true });
    await use(project);
    if (simctl('listapps', udid!).includes(APP)) simctl('uninstall', udid!, APP);
  },
});

const config = (options: object) =>
  `export default { timeout: 120_000, expect: { timeout: 20_000 }, use: { iosOptions: ${JSON.stringify({ app: 'app/build/Shopping.app', udid: 'CORE-DEVICE-ID', ...options })} } };\n`;
const spec = (body: string) => `import { test, expect } from 'everytest';\ntest('one', async ({ ios }) => {\n${body}\n});\n`;

test.skip(!udid, 'EVERYTEST_IOS_SIMULATOR has to be a simulator that runs and is only there for this');

test('the tests for a simulator run unchanged, and leave nothing behind', async ({ phone }) => {
  const before = apps();
  const same = await phone.run(['cat', join(example, 'shopping.spec.ts')]);
  phone.write({ 'shopping.spec.ts': same.stdout.replaceAll("app: 'app/build/Shopping.app',", "app: 'app/build/Shopping.app', udid: 'CORE-DEVICE-ID',"), 'everytest.config.ts': config({}) });
  const { exitCode, said } = await phone.check('--grep-invert', 'turns and gets dark|loses its permissions unused');
  expect(said).toMatch(/^ {2}\d+ passed/m);
  expect(exitCode).toBe(0);
  expect(phone.read('asked')).toContain('device install app');
  expect(apps()).toBe(before);
});

test('says what only works in a simulator', async ({ phone }) => {
  const body = `await expect(ios.allow('${APP}', { camera: 'deny' })).rejects.toThrow('only works in a simulator');
    await expect(ios.addMedia(['a.png'])).rejects.toThrow('only works in a simulator');`;
  phone.write({ 'a.spec.ts': spec(body), 'everytest.config.ts': config({}) });
  expect((await phone.check()).said).toContain('1 passed');
});

test('dark mode and a turn are undone', async ({ phone }) => {
  const [before, since] = [apps(), now()];
  const body = `await ios.setColorScheme('dark');
    expect(await ios.colorScheme()).toBe('dark');
    await ios.setOrientation('landscape');
    await expect(ios.getByRole('heading', { name: 'Shopping' })).toBeVisible();`;
  phone.write({ 'a.spec.ts': spec(body), 'everytest.config.ts': config({}) });
  const { exitCode, said } = await phone.check();
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
  await expect.poll(() => asked(since), { timeout: 30_000 }).toEqual(['2', '1']);
  expect(apps()).toBe(before);
});

test('a run that is killed leaves nothing behind either', async ({ phone }) => {
  const [before, since] = [apps(), now()];
  phone.write({ 'a.spec.ts': spec("await ios.setColorScheme('dark');\nawait new Promise((resolve) => setTimeout(resolve, 100_000));"), 'everytest.config.ts': config({}) });
  const isDark = `/usr/bin/xcrun simctl ${LOG.map((part) => `'${part}'`).join(' ')} --start '${since}' 2> /dev/null | grep -q 'mode to: 2'`;
  const { said } = await phone.run(['bash', '-c', `${everytest} check --no-session > run.log 2>&1 & run=$!
    for i in $(seq 200); do ${isDark} && break; sleep 1; done
    ${isDark} || cat run.log
    pkill -9 -P $run; kill -9 $run`]);
  expect(said).toBe('');
  await expect.poll(apps, { timeout: 90_000 }).toBe(before);
  await expect.poll(() => asked(since), { timeout: 30_000 }).toEqual(['2', '1']);
});

test('an app that was there is not replaced', async ({ phone }) => {
  simctl('install', udid!, phone.at('app/build/Shopping.app'));
  phone.write({ 'a.spec.ts': spec(''), 'everytest.config.ts': config({}) });
  expect((await phone.check()).said).toContain(`${APP} is on the phone already`);
  expect(phone.read('asked')).not.toMatch(/install app .*[Ss]hopping/);
  expect(simctl('listapps', udid!)).toContain(APP);
});

const OBSTACLES: [title: string, is: object, says: string][] = [
  ['locked', { locked: true }, 'Auto-Lock'],
  ['not trusted', { connection: { pairingState: 'unpaired' } }, 'tap Trust'],
  ['without developer mode', { device: { developerModeStatus: 'disabled' } }, 'Privacy & Security > Developer Mode'],
  ['out of reach', { connection: { tunnelState: 'unavailable' } }, 'cannot be reached'],
  ['too old', { device: { osVersionNumber: '16.7' } }, 'iOS 17 or newer'],
];
for (const [title, is, says] of OBSTACLES) {
  test(`says the next step for a phone that is ${title}`, async ({ phone }) => {
    phone.write({ 'a.spec.ts': spec(''), 'everytest.config.ts': config({ udid: 'Stand-in' }) });
    const { exitCode, said } = await phone.run([everytest, 'check', '--no-session'], { PHONE_IS: JSON.stringify(is) });
    expect(exitCode).toBe(1);
    expect(said).toContain(says);
    expect(phone.read('asked')).not.toContain('install');
  });
}

test('a phone that nobody named is not used', async ({ phone }) => {
  const plist = phone.at('app/build/Shopping.app/Info.plist');
  await phone.run(['plutil', '-replace', 'CFBundleSupportedPlatforms', '-json', '["iPhoneOS"]', plist]);
  phone.write({ 'a.spec.ts': spec(''), 'everytest.config.ts': config({ udid }) });
  expect((await phone.check()).said).toContain(`iosOptions: { udid: '${udid}' }`);
  expect(phone.read('asked').trim()).toMatch(/^list devices/);
});
