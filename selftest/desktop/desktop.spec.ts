// Tests apps of this Mac with the EveryTest in EVERYTEST_UNDER_TEST. Whoever runs this file has to be another one.
import { execFileSync } from 'node:child_process';
import { existsSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { test as base, expect } from 'everytest';

const EXAMPLES = join(__dirname, '../../examples/desktop');
const SUITES = join(__dirname, 'suites');

const mayUseApps = () => {
  const script = "ObjC.import('ApplicationServices'); $.AXIsProcessTrusted()";
  return execFileSync('osascript', ['-l', 'JavaScript', '-e', script], { encoding: 'utf8' }).trim() === 'true';
};

type Run = { exitCode: number; said: string };

const test = base.extend<{ check: (folder: string, ...given: string[]) => Promise<Run> }>({
  check: async ({ terminal }, use, info) => {
    test.skip(process.platform !== 'darwin', 'these apps are for a Mac');
    test.skip(!mayUseApps(), 'this terminal may not use other apps: System Settings › Privacy & Security › Accessibility');
    const everytest = process.env.EVERYTEST_UNDER_TEST;
    if (!everytest) throw new Error('EVERYTEST_UNDER_TEST has to be the path of the everytest to test');
    if (realpathSync(everytest) === realpathSync(process.execPath)) throw new Error('this everytest cannot judge itself');
    if (!existsSync(join(EXAMPLES, 'app/build/Notes.app'))) throw new Error('first run examples/desktop/app/build.sh');
    await use(async (folder, ...given) => {
      const command = [everytest, 'check', '--no-session', '--output', info.outputPath('run'), ...given];
      const { stdout, stderr, exitCode } = await terminal.exec(command, { cwd: folder, env: { NO_COLOR: '1' } });
      return { exitCode, said: stdout + stderr };
    });
  },
});

test('the tests of the example pass, and nothing comes to the front', async ({ check, terminal }) => {
  await terminal.run(['osascript', '-l', 'JavaScript', join(__dirname, 'screen.js'), '100'], { columns: 400 });
  await expect(terminal.getByText('SEEN').first()).toBeVisible();

  const { exitCode, said } = await check(EXAMPLES, 'notes.spec.ts');
  expect(said).toContain('7 passed');
  expect(exitCode).toBe(0);

  const seen = (await terminal.output()).split('\n').filter((line) => line.startsWith('SEEN '));
  const owners = seen.flatMap((line) => JSON.parse(line.slice(5)) as string[]);
  expect(owners.length).toBeGreaterThan(0);
  expect(owners).not.toContain('Notes');
});

test('a test that does not hold fails, with what was on the screen', async ({ check }) => {
  const { exitCode, said } = await check(SUITES, 'misses.spec.ts');
  expect(exitCode).toBe(1);
  expect(said).toContain('2 failed');
  expect(said).not.toContain('passed');
  expect(said).toMatch(/Expected.*2 notes, yellow, size 12/);
  expect(said).toMatch(/Received.*1 notes, yellow, size 12/);
  expect(said).toContain('at misses.spec.ts:6:');
  expect(said).toContain('at misses.spec.ts:10:');
  // The screen of the first has the note, that of the second the buttons that are there instead.
  expect(said).toContain('Buy milk');
  expect(said).toMatch(/button.*"Add"/);
});

test('an app that crashes is told as such, and the next test gets another', async ({ check }) => {
  const { exitCode, said } = await check(SUITES, 'crashes.spec.ts');
  expect(exitCode).toBe(1);
  expect(said).toContain('The app crashed with signal 5');
  expect(said).toMatch(/✗.*goes on with an app that is gone/);
  expect(said).toMatch(/✓.*gets an app of its own after that/);
});

test('an app that is not there is told as such', async ({ check }) => {
  const { exitCode, said } = await check(SUITES, '-c', 'missing.config.ts', 'crashes.spec.ts');
  expect(exitCode).toBe(1);
  expect(said).toContain('Nowhere.app');
  expect(said).not.toContain('passed');
});
