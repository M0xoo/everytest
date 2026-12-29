// Whether apps are tested without taking the mouse, the front window or the keyboard, and several at once: told by a bystander and by what
// the apps write down, not by EveryTest. For a computer that nobody uses, as it presses keys.
// usage: node check.mjs <everytest> <everytest with mistakes, of bench/desktop/plant.py> <bystander>
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

const [everytest, planted, bystander] = process.argv.slice(2);
const pause = (time) => new Promise((done) => setTimeout(done, time));
const problems = [];
const check = (what, holds, seen) => {
  console.log(`${holds ? '✓' : '✗'} ${what}${seen === undefined ? '' : `: ${seen}`}`);
  if (!holds) problems.push(what);
};
const start = (command, args, options) => {
  const child = spawn(command, args, { stdio: ['pipe', 'pipe', 'inherit'], ...options });
  let said = '';
  child.stdout.setEncoding('utf8').on('data', (text) => (said += text));
  return { child, ended: new Promise((done, fail) => child.on('error', fail).on('close', (code) => done({ code, said }))) };
};
const run = (command, args, options) => start(command, args, options).ended;

const watcher = spawn(bystander, ['watch'], { stdio: ['pipe', 'pipe', 'inherit'] });
const seen = [];
createInterface(watcher.stdout).on('line', (line) => seen.push(JSON.parse(line)));
const last = () => seen.at(-1);
const until = async (what, is) => {
  for (const end = Date.now() + 10_000; Date.now() < end; await pause(20)) if (seen.length && is()) return check(what, true);
  check(what, false, JSON.stringify(last()));
};
const isInFront = () => last().front === watcher.pid;

/** Runs the tests, and answers what the bystander saw meanwhile and what the apps wrote down. */
const use = async (command, workers, env = {}) => {
  const effects = mkdtempSync(join(tmpdir(), 'effects-'));
  const from = seen.length - 1;
  const { code, said } = await run(command, ['check', '--no-session', '--reporter=list', `--workers=${workers}`], { env: { ...process.env, EFFECTS: effects, ...env } });
  await pause(200);
  const logs = readdirSync(effects).map((file) => readFileSync(join(effects, file), 'utf8').trim().split(/\r?\n/));
  return { code, said, logs, seen: seen.slice(from) };
};
/** Each app has all of one note, once, and nothing else in its field. */
const isWritten = (logs) => {
  const notes = logs.map((lines) => {
    const texts = lines.filter((line) => line.startsWith('text of title=')).map((line) => line.slice(14));
    const note = texts.findLast(Boolean) ?? '';
    const isWhole = /^Note \d$/.test(note) && texts.every((text) => note.startsWith(text));
    const once = (what) => lines.filter((line) => what.test(line)).length === 1;
    return isWhole && once(/^Pinned is true$/i) && once(/^clicked add$/i) ? note : '';
  });
  return notes.sort().join() === [1, 2, 3, 4, 5, 6].map((note) => `Note ${note}`).join();
};
const most = (seen) => Math.max(...seen.map(({ running }) => running));

await until('the bystander is in front', isInFront);
const isMac = process.platform === 'darwin';
const isLinux = process.platform === 'linux';
const { mouse } = last();
await run(bystander, ['move']);
await until('it notices a mouse that moves', () => String(last().mouse) !== String(mouse));
const other = start(bystander, ['cover']);
await until('it notices another window in front', () => last().front === other.child.pid);
await other.ended;
watcher.stdin.write('front\n');
await until('it is in front again', isInFront);

// The same app started by hand: what this check would see if one got in the way.
const examples = new URL('../../examples/desktop/', import.meta.url);
const byHand = isMac
  ? start('open', ['-n', fileURLToPath(new URL('app/build/Notes.app', examples))])
  : start(fileURLToPath(isLinux ? new URL('recorder.py', import.meta.url) : new URL('windows/build/Notes.exe', examples)), []);
await until('it notices an app that takes the front', () => last().running === 1 && !isInFront());
const lost = start(bystander, ['keys']);
await pause(500);
lost.child.stdin.end();
const { said: missed } = await lost.ended;
check('it notices keys that go to that app', missed.trim() !== '' && last().text === '', `${last().text.length} of ${missed.trim().length} letters`);
if (isMac) await run('pkill', ['-x', 'Notes']);
else byHand.child.kill();
await until('that app is gone', () => last().running === 0);
watcher.stdin.write('front\n');
await until('the bystander is in front once more', isInFront);

const others = isMac ? [[', apps that are shown', { SHOWN: '1' }]] : isLinux ? [[', apps on Wayland', { ON: 'wayland' }]] : [];
for (const [name, env] of [['', {}], ...others]) {
  const before = last().text;
  const typist = start(bystander, ['keys']);
  const { code, said, logs, seen } = await use(everytest, 2, env);
  typist.child.stdin.end();
  const sent = (await typist.ended).said.trim();
  await pause(500);
  check(`the tests pass${name}`, code === 0, said.trim().split('\n').at(-1).trim());
  check(`every app has its own note and nothing else${name}`, isWritten(logs), isWritten(logs) ? undefined : JSON.stringify(logs));
  check(`the mouse stays${name}`, new Set(seen.map(({ mouse }) => String(mouse))).size === 1, `${seen.length} records`);
  check(`the front window stays${name}`, seen.every(({ front }) => front === watcher.pid), [...new Set(seen.map(({ front }) => front))].join());
  const got = last().text.slice(before.length);
  check(`the keyboard stays${name}`, sent.length > 0 && got === sent, `${got.length} of ${sent.length} letters`);
  check(`several apps at once${name}`, most(seen) >= 2, most(seen));
}

const four = await use(everytest, 4);
check('four apps at once', four.code === 0 && isWritten(four.logs) && most(four.seen) >= 4, most(four.seen));
check('they take neither the mouse nor the front window', new Set(four.seen.map(({ mouse }) => String(mouse))).size === 1 && four.seen.every(({ front }) => front === watcher.pid));

const alone = await use(everytest, 1);
check('with one worker never two apps', alone.code === 0 && most(alone.seen) === 1, most(alone.seen));
for (const action of ['click', 'text']) {
  const { logs } = await use(planted, 2, { PLANTED: action });
  check(`notices when ${action} does nothing`, !isWritten(logs));
}
watcher.stdin.end();
console.log(problems.length ? `${problems.length} did not hold` : 'all of it holds');
process.exit(problems.length ? 1 : 0);
