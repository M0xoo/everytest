// Tests apps of Linux with the EveryTest in EVERYTEST_UNDER_TEST. Whoever runs this file has to be another one.
import { execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, readdirSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { test as base, expect } from 'everytest';

const EXAMPLES = join(__dirname, '../../examples/desktop/linux');
const SUITES = join(__dirname, 'suites');

type Run = { exitCode: number; said: string };
type Fixtures = { temporary: string; env: Record<string, string>; check: (folder: string, ...given: string[]) => Promise<Run> };

const test = base.extend<Fixtures>({
  temporary: async ({}, use) => use(mkdtempSync('/tmp/et-')),
  // Whatever would use the display, the clipboard or the bus of whoever sits there, finds nothing.
  env: async ({ temporary }, use) => {
    const nowhere = { DISPLAY: ':4711', WAYLAND_DISPLAY: 'nowhere', DBUS_SESSION_BUS_ADDRESS: 'unix:path=/nowhere' };
    await use({ ...nowhere, NO_COLOR: '1', TMPDIR: temporary, XDG_CACHE_HOME: join(temporary, 'cache') });
  },
  check: async ({ terminal, env }, use, info) => {
    test.skip(process.platform !== 'linux', 'these apps are for Linux');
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

/** What a run left behind: programs that still run, and folders of its displays. */
const left = (temporary: string) => {
  const known = execFileSync('ps', ['-eo', 'pid=,args=', 'e', '-ww'], { encoding: 'utf8', maxBuffer: 1 << 26 }).split('\n');
  const programs = known.filter((line) => line.includes(`XDG_RUNTIME_DIR=${temporary}/`)).map((line) => line.slice(0, 80));
  return [...programs, ...readdirSync(temporary).filter((name) => name.startsWith('everytest-'))];
};

for (const display of ['x11', 'wayland']) {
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

  test(`a run on ${display} that is killed leaves no program behind`, async ({ env, temporary }) => {
    test.skip(process.platform !== 'linux', 'these apps are for Linux');
    const given = ['check', '--no-session', `--project=${display}`, 'waits.spec.ts'];
    const run = spawn(process.env.EVERYTEST_UNDER_TEST!, given, { cwd: SUITES, env: { ...process.env, ...env }, stdio: 'ignore' });
    const runs = () => left(temporary).filter((line) => line.includes('notes.py')).length;
    await expect.poll(runs, { timeout: 30_000 }).toBeGreaterThan(0);
    run.kill('SIGKILL');
    await expect.poll(runs, { timeout: 10_000 }).toBe(0);
    await expect.poll(() => left(temporary).filter((line) => /Xvfb|sway|dbus-daemon|at-spi/.test(line)), { timeout: 10_000 }).toEqual([]);
  });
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
