// Tests apps of this Mac with the EveryTest in EVERYTEST_UNDER_TEST. Whoever runs this file has to be another one.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, readdirSync, realpathSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { type Terminal, test as base, expect } from 'everytest';

const EXAMPLES = join(__dirname, '../../examples/desktop');
const BOARD = join(EXAMPLES, 'linux/board');
const SUITES = join(__dirname, 'suites');
const GIVEN = ['kept', 'quiet', '4711'].join('-');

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
      const { stdout, stderr, exitCode } = await terminal.exec(command, { cwd: folder, env: { NO_COLOR: '1', GIVEN } });
      return { exitCode, said: stdout + stderr };
    });
  },
});

type Seen = { at: number; front: string; mouse: number[]; running: number; shown: { owner: string; title?: string; level: number }[] };

/** Starts to watch the screen, and answers what tells everything that was on it. */
const watch = async (terminal: Terminal, seconds = 100): Promise<() => Promise<Seen[]>> => {
  await terminal.run(['osascript', '-l', 'JavaScript', join(__dirname, 'screen.js'), String(seconds)], { columns: 400 });
  await expect(terminal.getByText('SEEN').first()).toBeVisible();
  return async () => {
    const lines = (await terminal.output()).split('\n').filter((line) => line.startsWith('SEEN '));
    return lines.map((line) => JSON.parse(line.slice(5)) as Seen);
  };
};

const ofNotes = (seen: Seen[]) =>
  seen.flatMap(({ at, shown }) => shown.filter(({ owner }) => owner === 'Notes').map(({ title, level }) => ({ at, title, level })));

/** Whoever sits at this Mac may move the mouse and change apps; at GitHub nobody does. */
const staysAsItWas = (seen: Seen[]) => {
  if (!process.env.CI) return;
  console.log(`in front: ${[...new Set(seen.map(({ front }) => front))].join(', ')}; the mouse: ${[...new Set(seen.map(({ mouse }) => mouse.join(' ')))].join(', ')}`);
  for (const { front, mouse } of seen) {
    expect(front).toBe('TextEdit');
    expect(mouse).toEqual(seen[0].mouse);
  }
};

test('the tests of the example pass, two apps at once, and nothing of them is on the screen', async ({ check, terminal }) => {
  const seen = await watch(terminal);
  // This one opens the menu of a button, which the next test is about.
  const { exitCode, said } = await check(EXAMPLES, 'notes.spec.ts', '--grep-invert=checks, chooses and slides', '--workers=2');
  expect(said).toContain('9 passed');
  expect(exitCode).toBe(0);

  const all = await seen();
  expect(all[0].shown.length).toBeGreaterThan(0);
  expect(ofNotes(all)).toEqual([]);
  expect(Math.max(...all.map(({ running }) => running))).toBeGreaterThanOrEqual(2);
  staysAsItWas(all);
});

test('apps that are shown leave the app in front, the keyboard and the mouse alone', async ({ check, terminal }) => {
  const seen = await watch(terminal);
  const { exitCode, said } = await check(EXAMPLES, 'shown.spec.ts');
  expect(said).toContain('5 passed');
  expect(exitCode).toBe(0);

  const all = await seen();
  expect(all.some(({ shown }) => shown.some(({ owner }) => owner === 'Workbench'))).toBe(true);
  staysAsItWas(all);
});

/** For how many milliseconds each time something was so, from one look at the screen to the next that differs. */
const times = (seen: Seen[], isSo: (look: Seen) => boolean) => {
  const found: number[] = [];
  let since: number | undefined;
  for (const look of seen) {
    if (isSo(look)) since ??= look.at;
    else if (since !== undefined) {
      found.push(look.at - since);
      since = undefined;
    }
  }
  return found.sort((a, b) => a - b);
};

// All of them come to the front by themselves as they start. Web pages stand still where nobody can see them, so an app with one stays on the screen.
for (const { name, folder, given, passes, owner, isHidden } of [
  { name: 'an app', folder: SUITES, given: ['forward.spec.ts', '--repeat-each=3'], passes: 3, owner: 'Notes', isHidden: true },
  { name: 'an app with a web page', folder: EXAMPLES, given: ['workbench.spec.ts'], passes: 9, owner: 'Workbench', isHidden: false },
  { name: 'a Tauri app', folder: BOARD, given: ['--project=board', '--repeat-each=3'], passes: 12, owner: 'Board', isHidden: false },
  { name: 'a shown Tauri app', folder: BOARD, given: ['--project=board, shown', '--repeat-each=3'], passes: 12, owner: 'Board', isHidden: false },
]) {
  test(`${name} that comes to the front is behind again at once`, async ({ check, terminal }) => {
    test.skip(!process.env.CI, 'whoever sits at this Mac may change apps');
    if (!existsSync(join(BOARD, 'target/Board.app'))) throw new Error('first build examples/desktop/linux/board and run its bundle.sh');
    const AT_ONCE = 500;
    const seen = await watch(terminal);
    const { exitCode, said } = await check(folder, ...given, '--workers=1');
    expect(said).toContain(`${passes} passed`);
    expect(exitCode).toBe(0);

    await expect.poll(async () => (await seen()).at(-1)!.front).toBe('TextEdit');
    const all = await seen();
    const inFront = times(all, ({ front }) => front !== 'TextEdit');
    const onScreen = times(all, ({ shown }) => shown.some((window) => window.owner === owner && window.level === 0));
    console.log(`${name}: ms in front ${inFront.join(' ')}; ms on the screen ${onScreen.join(' ')}`);
    expect(inFront.at(-1) ?? 0).toBeLessThan(AT_ONCE);
    if (isHidden) expect(onScreen.at(-1) ?? 0).toBeLessThan(AT_ONCE);
    else expect(onScreen.at(-1)).toBeGreaterThan(AT_ONCE);
    expect(new Set(all.map(({ mouse }) => mouse.join(' '))).size).toBe(1);
  });
}

test('only the menu of a button is on the screen, while it is open', async ({ check, terminal }) => {
  const POPUP_MENU = 101;
  const FADES_WITHIN = 500;
  const seen = await watch(terminal);
  const { exitCode, said } = await check(SUITES, 'menu.spec.ts');
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);

  const time = (what: string) => Number(said.match(new RegExp(`MENU ${what} (\\d+)`))?.[1]);
  const [opens, closed] = [time('opens'), time('closed')];
  const windows = ofNotes(await seen());
  console.log(`the menu was open from ${opens} to ${closed}; windows of Notes: ${JSON.stringify(windows)}`);
  expect(windows.length).toBeGreaterThan(0);
  const isMenu = ({ at, level }: { at: number; level: number }) => level === POPUP_MENU && at >= opens && at <= closed + FADES_WITHIN;
  expect(windows.filter((window) => !isMenu(window))).toEqual([]);
  staysAsItWas(await seen());
  // It has gone again, which the next look at the screen tells.
  await expect.poll(async () => ofNotes((await seen()).slice(-1))).toEqual([]);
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

test('a step that fails shows what it was to type, unless that is for a password', async ({ check }) => {
  const run = (which: string) => check(SUITES, 'fields.spec.ts', '--grep', which);
  const { exitCode, said } = await run('a field that is not ready');
  expect(exitCode).toBe(1);
  expect(said).toContain(`getByPlaceholder('Customer').fill('${GIVEN}')`);

  const password = await run('a password field');
  expect(password.exitCode).toBe(1);
  expect(password.said).toContain("getByPlaceholder('Password').fill('•••')");
  expect(password.said).not.toContain(GIVEN);

  const { said: missing } = await run('is not there');
  expect(missing).toContain("getByPlaceholder('Street').fill('•••') (hidden: the field was not found)");
  expect(missing).not.toContain(GIVEN);
});

test('an app that is not there is told as such', async ({ check }) => {
  const { exitCode, said } = await check(SUITES, '-c', 'missing.config.ts', 'crashes.spec.ts');
  expect(exitCode).toBe(1);
  expect(said).toContain('Nowhere.app');
  expect(said).not.toContain('passed');
});

test('macOS shows a dialog and writes a report about a crash only for apps that are not tested', async ({ check, terminal }) => {
  test.skip(!process.env.CI, 'it may be switched off on this Mac, and somebody else may change apps');
  test.setTimeout(180_000);
  const reports = (app: string) => readdirSync(join(homedir(), 'Library/Logs/DiagnosticReports')).filter((name) => name.startsWith(app) && name.endsWith('.ips')).length;
  const seen = await watch(terminal, 180);
  const dialogs = async () => (await seen()).at(-1)!.shown.filter(({ owner }) => owner === 'UserNotificationCenter');
  const before = { Notes: reports('Notes'), Workbench: reports('Workbench') };

  for (let time = 0; time < 5; time++) {
    const { said } = await check(SUITES, 'crashes.spec.ts');
    expect(said).toContain('The app crashed with signal 5 (SIGTRAP)');
    expect(said).toMatch(/Where it crashed:[^]*Notes: .*Notes/);
  }

  // The control: the same crash of an app that somebody else started, seen in the same way.
  execFileSync('open', ['-n', '-g', '-j', join(EXAMPLES, 'app/build/Workbench.app')]);
  await expect.poll(() => spawnSync('pkill', ['-TRAP', '-x', 'Workbench']).status, { timeout: 10_000 }).toBe(0);
  const began = Date.now();
  await expect.poll(() => reports('Workbench'), { timeout: 60_000 }).toBeGreaterThan(before.Workbench);
  await expect.poll(async () => (await dialogs()).length, { timeout: 30_000 }).toBe(1);
  staysAsItWas((await seen()).filter(({ at }) => at < began));
  expect(reports('Notes')).toBe(before.Notes);
  execFileSync('osascript', ['-e', 'tell application "System Events" to tell process "UserNotificationCenter" to click button "Ignore" of window 1']);
});

test('types into the field of a web page also when the app is in front', async ({ check }) => {
  test.skip(!process.env.CI, 'it takes the front');
  const { exitCode, said } = await check(SUITES, 'front.spec.ts');
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
});

test('the page of an app that stays hidden is drawn and scrolls', async ({ check, terminal }) => {
  const seen = await watch(terminal);
  const { exitCode, said } = await check(SUITES, 'hidden-page.spec.ts', '--workers=1', '-g', 'hidden');
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
  const all = await seen();
  expect(all.flatMap(({ shown }) => shown.filter(({ owner }) => owner === 'Workbench'))).toEqual([]);
  staysAsItWas(all);
});
