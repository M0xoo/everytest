// Which device a test gets, and what is said about one that is not ready. A stand-in for the adb server says what is connected.
import { createServer } from 'node:net';
import { expect, test as base } from '../project';

const test = base.extend<{ plugged: (devices: Record<string, string>) => Promise<string[]> }>({
  /** Answers with all that was asked of adb from then on. */
  plugged: async ({ project }, use) => {
    const asked: string[] = [];
    let devices: Record<string, string> = {};
    const server = createServer((socket) => {
      socket.on('error', () => {});
      socket.once('data', (data) => {
        const service = data.toString().slice(4);
        asked.push(service);
        const answer = (text: string) => socket.end(`OKAY${text.length.toString(16).padStart(4, '0')}${text}`);
        if (service === 'host:devices') return answer(Object.entries(devices).map(([name, state]) => `${name}\t${state}\n`).join(''));
        if (service.startsWith('host:connect:')) return answer(`failed to connect to '${service.slice(13)}': Connection refused`);
        const why = 'the stand-in has no devices behind it';
        socket.end(`FAIL${why.length.toString(16).padStart(4, '0')}${why}`);
      });
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    // No Android SDK, and so no emulator to start.
    Object.assign(project.env, {
      ANDROID_ADB_SERVER_PORT: String((server.address() as { port: number }).port),
      ANDROID_HOME: project.directory,
      ANDROID_SDK_ROOT: null,
      HOME: project.directory,
      PATH: '/usr/bin:/bin',
    });
    await use(async (found) => {
      devices = found;
      return asked;
    });
    await new Promise((resolve) => server.close(resolve));
  },
});

const spec = "import { test } from 'everytest';\ntest('one', async ({ android }) => {});\n";
const config = (options: object) => `export default { use: { androidOptions: ${JSON.stringify(options)} } };\n`;

test('leaves a phone alone that nobody named, and says how to name it', async ({ project, plugged }) => {
  const asked = await plugged({ PHONE1: 'device' });
  project.write({ 'a.spec.ts': spec });
  const { exitCode, said } = await project.check();
  expect(exitCode).toBe(1);
  expect(said).toContain("androidOptions: { serial: 'PHONE1' }");
  expect(asked.filter((service) => service !== 'host:devices')).toEqual([]);
});

test('uses the phone that is named, and no other', async ({ project, plugged }) => {
  const asked = await plugged({ PHONE1: 'device', PHONE2: 'device' });
  project.write({ 'a.spec.ts': spec, 'everytest.config.ts': config({ serial: 'PHONE2' }) });
  await project.check();
  expect([...new Set(asked.filter((service) => service.startsWith('host:transport')))]).toEqual(['host:transport:PHONE2']);
});

test('--device goes before the config', async ({ project, plugged }) => {
  const asked = await plugged({ PHONE1: 'device', PHONE2: 'device', PHONE3: 'device' });
  project.write({ 'a.spec.ts': spec + spec.split('\n')[1]!.replace('one', 'two'), 'everytest.config.ts': config({ serial: 'PHONE3' }) });
  await project.check('--device', 'PHONE2,PHONE1', '--fully-parallel', '--workers', '2');
  const used = asked.filter((service) => service.startsWith('host:transport'));
  expect([...new Set(used)].every((service) => /PHONE[12]$/.test(service))).toBe(true);
  expect(used.length).toBeGreaterThan(0);
});

const PROBLEMS: [name: string, state: string | undefined, says: string][] = [
  ['PHONE1', 'unauthorized', 'tap Allow'],
  ['PHONE1', 'offline', 'unplug it and plug it in again'],
  ['192.0.2.1:5555', 'offline', 'Turn wireless debugging off and on again'],
  ['PHONE1', 'no permissions (user is not in the plugdev group)', 'may not open the USB device'],
  ['PHONE1', 'recovery', 'adb calls it "recovery"'],
  ['PHONE1', undefined, 'there is no device PHONE1; those that are ready: PHONE2'],
  ['192.0.2.1:5555', undefined, 'Connection refused'],
];

for (const [name, state, says] of PROBLEMS) {
  test(`says what is in the way of ${name}: ${state ?? 'not there'}`, async ({ project, plugged }) => {
    await plugged({ PHONE2: 'device', ...(state && { [name]: state }) });
    project.write({ 'a.spec.ts': spec, 'everytest.config.ts': config({ serial: name }) });
    const { exitCode, said } = await project.check();
    expect(exitCode).toBe(1);
    expect(said).toContain(says);
  });
}
