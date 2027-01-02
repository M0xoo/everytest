// Tests apps of Linux with the EveryTest in EVERYTEST_UNDER_TEST. Whoever runs this file has to be another one.
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { test as base, expect } from 'everytest';

const EXAMPLES = join(__dirname, '../../examples/desktop/linux');
const SUITES = join(__dirname, 'suites');

const has = (command: string, ...given: string[]) => spawnSync(command, given).status === 0;
const canRun =
  process.platform === 'linux' &&
  has('sway', '--version') &&
  ['3.0', '4.0'].every((version) => has('/usr/bin/python3', '-c', `import PyQt6, gi; gi.require_version("Gtk", "${version}")`));

type Run = { exitCode: number; said: string };
type Fixtures = { temporary: string; records: () => string[][]; env: Record<string, string>; check: (folder: string, ...given: string[]) => Promise<Run> };

const test = base.extend<Fixtures>({
  temporary: async ({}, use) => use(mkdtempSync('/tmp/et-')),
  // Whatever would use the display, the clipboard or the bus of whoever sits there, finds nothing.
  env: async ({ temporary }, use) => {
    const nowhere = { DISPLAY: ':4711', WAYLAND_DISPLAY: 'nowhere', DBUS_SESSION_BUS_ADDRESS: 'unix:path=/nowhere' };
    await use({ ...nowhere, NO_COLOR: '1', TMPDIR: temporary, XDG_CACHE_HOME: join(temporary, 'cache') });
  },
  records: async ({ temporary, env }, use) => {
    env.RECORDS = join(temporary, 'records');
    mkdirSync(env.RECORDS);
    await use(() => readdirSync(env.RECORDS).map((name) => readFileSync(join(env.RECORDS, name), 'utf8').trim().split('\n')).sort());
  },
  check: async ({ terminal, env }, use, info) => {
    test.skip(!canRun, 'these apps need Linux with GTK, Qt and Sway');
    const everytest = process.env.EVERYTEST_UNDER_TEST;
    if (!everytest) throw new Error('EVERYTEST_UNDER_TEST has to be the path of the everytest to test');
    if (realpathSync(everytest) === realpathSync(process.execPath)) throw new Error('this everytest cannot judge itself');
    await use(async (folder, ...given) => {
      const command = [everytest, 'check', '--no-session', '--output', info.outputPath('run'), ...given];
      const { stdout, stderr, exitCode } = await terminal.exec(command, { cwd: folder, env });
      return { exitCode, said: stdout + stderr };
    });
  },
});

/** What the app of each test in effects.spec.ts has to write down, no more and no less. */
const EFFECTS = [
  ['Emptied', 'Polished', 'Emptied'],
  ['Chose Tool 2', 'Chose Tool 4', 'Opened Tool 4'],
  ['Scrolled down', 'Chose Tool 150', 'Scrolled up', 'Chose Tool 1'],
  ['Made of pine', 'Made of oak', 'Light on', 'Light off', 'Wood Ash', 'Wood Oak', 'Count 7', 'Count 9'],
  ['Letter a', 'Letter aa', 'Letter aab', 'Letter aa', 'Letter a', 'Letter aé'],
  ['Dropped Card', 'Emptied', 'Dropped Card'],
].sort();

/** What a run left behind: programs that still run, and folders of its displays. */
const left = (temporary: string) => {
  const known = execFileSync('ps', ['-eo', 'pid=,args=', 'e', '-ww'], { encoding: 'utf8', maxBuffer: 1 << 26 }).split('\n');
  const programs = known.filter((line) => line.includes(`XDG_RUNTIME_DIR=${temporary}/`)).map((line) => line.slice(0, 200));
  return [...programs, ...readdirSync(temporary).filter((name) => name.startsWith('everytest-'))];
};

for (const display of ['x11', 'wayland']) {
  test(`every action on ${display} has its effect once, as the app itself wrote down`, async ({ records, check }) => {
    const { said } = await check(SUITES, `--project=effects on ${display}`, 'effects.spec.ts');
    expect(said).toContain('6 passed');
    expect(records()).toEqual(EFFECTS);
  });

  test(`no action on ${display} passes when the app ignores it`, async ({ records, env, check }) => {
    env.IGNORES = '1';
    const { said } = await check(SUITES, `--project=effects on ${display}`, 'effects.spec.ts');
    expect(said).toContain('6 failed');
    expect(said).not.toContain('passed');
    expect(records().flat().filter((line) => line && !line.startsWith('Scrolled'))).toEqual([]);
  });

  test(`the tests of the example pass on ${display}, and leave nothing behind`, async ({ check, temporary }) => {
    const { exitCode, said } = await check(EXAMPLES, `--project=notes on ${display}`);
    expect(said).toMatch(/\d+ passed/);
    expect(said).not.toContain('failed');
    expect(exitCode).toBe(0);
    await expect.poll(() => left(temporary)).toEqual([]);
  });

  test(`a test that does not hold fails on ${display}, with what was on the screen`, async ({ check }, info) => {
    const { exitCode, said } = await check(SUITES, `--project=${display}`, 'misses.spec.ts');
    expect(exitCode).toBe(1);
    expect(said).toContain('3 failed');
    expect(said).not.toContain('passed');
    expect(said).toContain('at misses.spec.ts:6:');
    expect(said).toContain('at misses.spec.ts:10:');
    expect(said).toContain('at misses.spec.ts:14:');
    // The screen of the first has the note, that of the second the buttons that are there instead.
    expect(said).toContain('Buy milk');
    expect(said).toMatch(/button.*"Add"/);
    const files = readdirSync(info.outputPath('run'), { recursive: true }).map(String);
    expect(files.filter((name) => name.endsWith('.png'))).toHaveLength(3);
  });

  test(`an app that crashes on ${display} is told as such, and the next test gets another`, async ({ check }) => {
    const { exitCode, said } = await check(SUITES, `--project=${display}`, 'crashes.spec.ts');
    expect(exitCode).toBe(1);
    expect(said).toContain('The app crashed with signal 6');
    expect(said).toMatch(/✗.*goes on with an app that is gone/);
    expect(said).toMatch(/✓.*gets an app of its own after that/);
  });

  test(`two apps at once on ${display} have a clipboard and a keyboard each`, async ({ check }) => {
    const { exitCode, said } = await check(SUITES, `--project=${display}`, '--fully-parallel', '--workers=2', 'alone.spec.ts');
    expect(said).toContain('2 passed');
    expect(exitCode).toBe(0);
  });

  for (const toolkit of ['gtk3', 'gtk4', 'qt']) {
    test(`a password typed into ${toolkit} on ${display} is written nowhere`, async ({ check, env }, info) => {
      env.TYPED = 'swordfish';
      const { exitCode, said } = await check(SUITES, `--project=secrets in ${toolkit} on ${display}`, 'secrets.spec.ts');
      expect(exitCode).toBe(1);
      expect(said).toContain('Ada Lovelace');
      expect(said).toContain('18 letters');
      expect(said).toContain("getByText('Never')");
      const run = info.outputPath('run');
      const files = readdirSync(run, { recursive: true }).map(String).filter((name) => /\.\w+$/.test(name));
      const texts = files.map((name) => readFileSync(join(run, name), 'latin1'));
      expect([said, ...texts].filter((text) => text.includes('swordfish'))).toEqual([]);
    });
  }

  for (const killed of ['run', 'plugin']) {
    test(`a ${killed} on ${display} that is killed leaves no program behind`, async ({ env, temporary }) => {
      test.skip(!canRun, 'these apps need Linux with GTK, Qt and Sway');
      const given = ['check', '--no-session', `--project=${display}`, 'waits.spec.ts'];
      const run = spawn(process.env.EVERYTEST_UNDER_TEST!, given, { cwd: SUITES, env: { ...process.env, ...env }, stdio: 'ignore' });
      const runs = () => left(temporary).filter((line) => line.includes('notes.py')).length;
      await expect.poll(runs, { timeout: 30_000 }).toBeGreaterThan(0);
      if (killed === 'run') run.kill('SIGKILL');
      else execFileSync('pkill', ['-KILL', '-P', `${run.pid}`, 'everytest-deskt']);
      await expect.poll(runs, { timeout: 10_000 }).toBe(0);
      await expect.poll(() => left(temporary).filter((line) => /Xvfb|sway|dbus-daemon|at-spi/.test(line)), { timeout: 10_000 }).toEqual([]);
    });
  }
}

test('an app that tells nothing to assistive technology is told as such', async ({ check }) => {
  const { exitCode, said } = await check(SUITES, '--project=silent', 'crashes.spec.ts');
  expect(exitCode).toBe(1);
  expect(said).toContain('does not say what is in it');
  expect(said).not.toContain('passed');
});

test('an app that is not there is told as such', async ({ check }) => {
  const { exitCode, said } = await check(SUITES, '--project=missing', 'crashes.spec.ts');
  expect(exitCode).toBe(1);
  expect(said).toContain('nowhere');
  expect(said).not.toContain('passed');
});
