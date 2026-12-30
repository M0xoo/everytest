// EveryTest against Flashwright, a faster fork of Playwright, on the same 24 files: each as it comes, and with the same
// isolation. Prints a table and writes flashwright.json.
// usage: node bench/flashwright.mjs <empty folder> <everytest> [--rounds 40] [--time <folder of relay.mjs and split.mjs>]
//
// Decided before the first run: a row is won when the 99 % range of the middle ratio of its rounds lies under 1 on every
// machine. No round is left out.
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { cpus, loadavg } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { parseArgs } from 'node:util';

const FLASHWRIGHT = '1.64.1-flashwright.22', PLAYWRIGHT = '1.66.1';
const TESTS = 24, ONE = 'tests/adding-todos/should-add-single-todo.spec.ts', PAUSE = 1000;
const { values: options, positionals } = parseArgs({ allowPositionals: true, options: { rounds: { type: 'string', default: '40' }, time: { type: 'string' } } });
const root = resolve(positionals[0]), binary = realpathSync(positionals[1]), rounds = Number(options.rounds);
const here = import.meta.dirname;

const must = (command, args, cwd) => {
  const { status } = spawnSync(command, args, { cwd, stdio: ['ignore', 'inherit', 'inherit'] });
  if (status !== 0) throw new Error(`${command} ${args.join(' ')}: exit code ${status}`);
};

// --- one folder for each way, as a warm session belongs to a folder and its settings ---

const theirs = ['node_modules/.bin/playwright', 'test'];
const WAYS = {
  'EveryTest': { command: [binary, 'check'] },
  'EveryTest, shared': { command: [binary, 'check', '--isolate', 'false'] },
  'EveryTest, spare': { command: [realpathSync(process.env.SPARE), 'check', '--isolate', 'false'] },
  'Flashwright': { command: theirs, package: `flashwright-test@${FLASHWRIGHT}` },
  'Flashwright, strict': { command: theirs, package: `flashwright-test@${FLASHWRIGHT}`, env: { FLASHWRIGHT_ISOLATION: 'strict' } },
  'Playwright': { command: theirs, package: `@playwright/test@${PLAYWRIGHT}` },
};
/** Ours, theirs, and what is the same about them. */
const PAIRS = [
  ['EveryTest', 'Flashwright', 'each as it comes'],
  ['EveryTest', 'Flashwright, strict', 'a new context for each test'],
  ['EveryTest, shared', 'Flashwright', 'one context for all tests of a worker'],
  ['EveryTest, spare', 'Flashwright', 'the same with a spare tab'],
  ['EveryTest, spare', 'EveryTest, shared', 'the spare tab against main'],
];
const TIMED = Object.keys(WAYS).filter((way) => way !== 'Playwright');
const CASES = { '24 tests, 1 worker': ['-j', '1'], '24 tests, 4 workers': ['-j', '4'], '96 tests, 4 workers': ['-j', '4', '--repeat-each', '4'] };
const expectedOf = (args) => TESTS * (args.includes('--repeat-each') ? 4 : 1);

mkdirSync(root, { recursive: true });
for (const [name, way] of Object.entries(WAYS)) {
  way.at = join(root, name.toLowerCase().replaceAll(/[^a-z]+/g, '-'));
  mkdirSync(way.at);
  for (const part of ['tests', 'bench.config.ts']) cpSync(join(here, 'todomvc', part), join(way.at, part), { recursive: true });
  writeFileSync(join(way.at, 'package.json'), '{ "private": true }');
  if (way.package) must('npm', ['install', '--ignore-scripts', '--no-audit', '--no-fund', '-D', `@playwright/test@npm:${way.package}`], way.at);
}
must('npx', ['playwright', 'install', '--with-deps', '--only-shell', 'chromium'], WAYS.Playwright.at);
const shell = spawnSync('node', ['-p', "require('@playwright/test').chromium.executablePath()"], { cwd: WAYS.Playwright.at, encoding: 'utf8' }).stdout.trim();
const browser = readdirSync(join(shell.replace(/.chromium-.*/, '')), { recursive: true }).filter((file) => file.endsWith('/chrome-headless-shell'));
if (browser.length !== 1) throw new Error(`which browser? ${browser.join(', ')}`);
const program = join(shell.replace(/.chromium-.*/, ''), browser[0]);
// Flashwright expects an older build; everybody gets the same one.
for (const { at, package: is } of Object.values(WAYS)) {
  if (!is) continue;
  const file = join(at, 'bench.config.ts');
  writeFileSync(file, readFileSync(file, 'utf8').replace("...devices['Desktop Chrome']", `$&, launchOptions: { executablePath: '${program}' }`));
}

// --- running ---

// Both sessions switch themselves off in CI.
const environment = { ...process.env, NO_COLOR: '1' };
for (const name of ['CI', 'GITHUB_ACTIONS']) delete environment[name];

async function run(name, args, { warm = false, env = {}, expected = TESTS, mayFail = false, isJson = false } = {}) {
  const { command: [command, ...rest], at, package: is, env: own } = WAYS[name];
  const all = [...rest, ...(is || warm ? [] : ['--no-session']), '-c', 'bench.config.ts', ...args];
  const child = spawn(command, all, { cwd: at, env: { ...environment, ...(is && !warm && { FLASHWRIGHT_SESSION: '0' }), ...own, ...env } });
  let said = '', wrong = '';
  child.stdout.on('data', (data) => (said += data));
  child.stderr.on('data', (data) => (wrong += data));
  const began = performance.now();
  // Not `close`: a session that a run leaves behind may keep the pipes.
  const closed = new Promise((done) => child.on('close', done));
  const code = await new Promise((done) => child.on('exit', done));
  const seconds = (performance.now() - began) / 1000;
  await Promise.race([closed, sleep(1000)]);
  if (!mayFail) {
    const passed = Number(/(\d+) passed/.exec(said)?.[1]);
    if (code || (!isJson && passed !== expected)) throw new Error(`${name} ${args.join(' ')}: exit code ${code}, ${passed} passed\n${said.slice(-2000)}${wrong.slice(-2000)}`);
  }
  return { seconds, code, said };
}

async function serve(file, env = {}) {
  const server = spawn('node', [file], { env: { ...process.env, ...env }, stdio: 'inherit' });
  for (let tries = 0; ; tries++) {
    if (await fetch('http://127.0.0.1:4199/').then(({ ok }) => ok, () => false)) return server;
    if (tries > 100) throw new Error('the app does not answer');
    await sleep(100);
  }
}
const stop = (server) => new Promise((done) => { server.on('exit', done); server.kill(); });

// --- what a run does, seen from the app's server: other runs than those that are timed ---

const effects = join(root, 'effects');
mkdirSync(effects);
let server = await serve(join(here, 'suites/web/server.mjs'), { EFFECTS: effects });
/**
 * What each page stored, one after the other, in no order of pages. The app stores an edited item twice, on Enter and as the
 * field goes away, and a test may end between the two with every tool: the same list twice in a row counts once.
 */
function seen() {
  const file = join(effects, 'log');
  const pages = Map.groupBy(existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n') : [], (line) => line.split(' ')[0]);
  const browsers = join(effects, 'browser');
  const by = existsSync(browsers) ? [...new Set(readFileSync(browsers, 'utf8').trim().split('\n'))] : [];
  for (const name of ['log', 'browser']) rmSync(join(effects, name), { force: true });
  return { stored: [...pages.values()].map((lines) => lines.map((line) => line.slice(line.indexOf(' '))).filter((list, at, all) => list !== all[at - 1]).join(' >')).sort(), by };
}
writeFileSync(join(effects, 'look'), '');
const effect = {}, browsers = {};
let reference;
for (const [title, args] of Object.entries(CASES)) for (const warm of [false, true]) {
  seen();
  await run('Playwright', args, { expected: expectedOf(args) });
  reference = JSON.stringify(seen().stored);
  if (reference.length < 20) throw new Error('nothing was stored: the effect cannot be compared');
  for (const name of TIMED) {
    if (warm) await run(name, args, { warm, expected: expectedOf(args) }); // starts the session
    seen();
    await run(name, args, { warm, expected: expectedOf(args) });
    const { stored, by } = seen();
    effect[`${title}, ${warm ? 'warm' : 'cold'}, ${name}`] = JSON.stringify(stored) === reference;
    (browsers[name] ??= new Set()).add(by.join(' and '));
    if (JSON.stringify(stored) !== reference) console.log(`DIFFERENT ${title} ${warm} ${name}\n${JSON.stringify(stored)}\n${reference}`);
  }
}
// A test that types something else must be seen, and one that expects something else must fail.
const planted = {};
for (const name of TIMED) {
  const file = join(WAYS[name].at, ONE), right = readFileSync(file, 'utf8');
  seen();
  writeFileSync(file, right.replaceAll('Buy groceries', 'Buy a car'));
  await run(name, CASES['one test'], { expected: 1 });
  const isSeen = JSON.stringify(seen().stored) !== reference;
  writeFileSync(file, right.replace("getByText('1 item left')).toBeVisible()", "getByText('2 items left')).toBeVisible({ timeout: 500 })"));
  const { code } = await run(name, CASES['one test'], { mayFail: true });
  writeFileSync(file, right);
  planted[name] = isSeen && code !== 0;
}
await stop(server);
console.log('the same effect as with Playwright:', effect);
console.log('planted differences noticed:', planted);
console.log('browsers:', Object.fromEntries(Object.entries(browsers).map(([name, by]) => [name, [...by]])));

// --- the times ---

server = await serve(join(here, 'todomvc/serve.mjs'));
const times = {};
const keep = (title, name, seconds) => ((times[title] ??= {})[name] ??= []).push(seconds);
for (let round = 0; round <= rounds; round++) { // the first fills caches and starts the sessions
  for (const [title, args] of Object.entries(CASES)) {
    const expected = expectedOf(args);
    const all = TIMED.flatMap((name) => [[name, false], [name, true]]);
    const first = (round * 3) % all.length;
    const order = [...all.slice(first), ...all.slice(0, first)];
    for (const [name, warm] of round % 2 ? order.reverse() : order) {
      await sleep(PAUSE);
      const kind = warm ? 'with the browser running' : 'first run';
      const { seconds } = await run(name, args, { warm, expected });
      if (round) keep(`${title}, ${kind}`, name, seconds);
      continue;
      const again = await run(name, args, { warm, expected });
      if (round) keep(`${title}, right after the last`, name, again.seconds);
    }
  }
  if (round % 10 === 0) console.log(`round ${round} of ${rounds}, load ${loadavg()[0].toFixed(1)}`);
}
await stop(server);
for (const one of [binary, process.env.SPARE]) spawnSync(one, ['stop', '--all'], { env: environment });

const middle = (values) => { const all = values.toSorted((a, b) => a - b), half = all.length >> 1; return all.length % 2 ? all[half] : (all[half - 1] + all[half]) / 2; };
function between(ratios) { // as in gate.mjs
  let state = 1;
  const random = () => (state = (state * 48271) % 2147483647) / 2147483647;
  const medians = Array.from({ length: 4000 }, () => middle(ratios.map(() => ratios[Math.floor(random() * ratios.length)])));
  medians.sort((a, b) => a - b);
  return [medians[19], medians[3980]];
}
const machine = cpus()[0].model;
console.log(`\n${machine}, ${rounds} rounds, Flashwright ${FLASHWRIGHT}`);
const rows = [];
for (const [ours, their, what] of PAIRS) {
  console.log(`\n${what}: ${ours} against ${their}\n\n| | EveryTest, s | Flashwright, s | ratio (99 % range) | |\n|---|---|---|---|---|`);
  for (const [title, by] of Object.entries(times)) {
    const ratios = by[ours].map((time, round) => time / by[their][round]), [low, high] = between(ratios), ratio = middle(ratios);
    const show = (values) => `${middle(values).toFixed(2)} (${Math.min(...values).toFixed(2)}-${Math.max(...values).toFixed(2)})`;
    const verdict = high < 1 ? 'faster' : low > 1 ? 'SLOWER' : 'not decided';
    console.log(`| ${title} | ${show(by[ours])} | ${show(by[their])} | ${ratio.toFixed(2)} (${low.toFixed(2)}-${high.toFixed(2)}) | ${verdict} |`);
    rows.push({ what, title, ours, their, ratio, low, high, verdict });
  }
}
writeFileSync(join(root, 'flashwright.json'), JSON.stringify({ machine, versions: { flashwright: FLASHWRIGHT, playwright: PLAYWRIGHT }, rounds, effect, planted, browsers: Object.fromEntries(Object.entries(browsers).map(([name, by]) => [name, [...by]])), rows, times }));

// --- the app's time, in runs of their own, as recording takes time ---

const isShared = (name) => name === 'EveryTest, shared' || name === 'Flashwright';

if (options.time) {
  must('node', [join(options.time, 'relay.mjs'), 'install', shell.replace(/.chromium-.*/, '')], root);
  mkdirSync(join(root, 'time'), { recursive: true });
  server = await serve(join(here, 'todomvc/serve.mjs'));
  const record = async (name, folder, more = {}) => {
    mkdirSync(folder, { recursive: true });
    const { said } = await run(name, ['-j', '1', '--reporter=json'], { env: { TIME_FOLDER: folder, FLASHWRIGHT_CDP_JSON: '1', ...more }, isJson: true });
    writeFileSync(join(folder, 'report.json'), said);
    const count = (end) => readdirSync(folder).filter((file) => file.endsWith(end)).length;
    for (let tries = 0; tries < 100 && count('.done') < count('.said'); tries++) await sleep(200);
    if (!count('.said')) throw new Error(`${name}: nothing was recorded`);
  };
  const label = (name) => name.toLowerCase().replaceAll(/[^a-z]+/g, '_');
  const place = (kind, name, end) => join(root, kind, isShared(name) ? 'shared' : 'new', `${label(name)}${end}`);
  const argsOf = (name) => { const at = place('time', name, '-1'); return join(at, readdirSync(at).find((file) => file.endsWith('.args'))); };
  const theirs = (name) => TIMED.find((other) => other.startsWith('Flashwright') && isShared(other) === isShared(name));
  const STREAM = '--disable-features=Translate,MediaRouter,OptimizationHints,PaintHolding,ScriptStreaming', LIMIT = '--renderer-process-limit=1';
  const ARMS = {
    'shared': ['EveryTest, shared', ''], 'shared, no streaming': ['EveryTest, shared', STREAM], 'shared, one process': ['EveryTest, shared', LIMIT],
    'shared, both': ['EveryTest, shared', `${STREAM} ${LIMIT}`], 'Flashwright': ['Flashwright', ''],
    'new': ['EveryTest', ''], 'new, no streaming': ['EveryTest', STREAM], 'Flashwright, strict': ['Flashwright, strict', ''],
  };
  const arms = Object.entries(ARMS);
  for (const [workers, rounds] of [[1, 30], [4, 20]]) {
    const seconds = Object.fromEntries(arms.map(([arm]) => [arm, []]));
    for (let round = 0; round <= rounds; round++) for (let at = 0; at < arms.length; at++) {
      const [arm, [name, more]] = arms[(at + round) % arms.length];
      const { seconds: took } = await run(name, ['-j', String(workers)], { env: { BROWSER_ADD: more } });
      if (round) seconds[arm].push(took);
    }
    console.log(`\nwhole runs, no recorder, ${workers} workers, ${rounds} rounds, first run\n\n| | middle, s | against its base, ratio (99 % range) | against Flashwright with the same isolation |\n|---|---|---|---|`);
    const against = (arm, base) => { const ratios = seconds[arm].map((took, round) => took / seconds[base][round]), [low, high] = between(ratios); return `${middle(ratios).toFixed(3)} (${low.toFixed(3)}-${high.toFixed(3)})`; };
    for (const [arm] of arms) console.log(`| ${arm} | ${middle(seconds[arm]).toFixed(3)} | ${against(arm, /^shared/.test(arm) ? 'shared' : /^new/.test(arm) ? 'new' : arm)} | ${against(arm, /^(shared|Flashwright$)/.test(arm) ? 'Flashwright' : 'Flashwright, strict')} |`);
    writeFileSync(join(root, 'time', `switches-${workers}.json`), JSON.stringify(seconds));
  }
  for (let round = 1; round <= 6; round++) for (const [arm, [name, more]] of arms) await record(name, join(root, 'time', isShared(name) ? 'shared' : 'new', `${label(arm)}-${round}`), { BROWSER_ADD: more });
  await stop(server);
  for (const kind of ['new', 'shared']) {
    console.log(`\nthe app's time, ${kind === 'new' ? 'a new context for each test' : 'one context for all tests'}, 1 worker\n`);
    must('node', [join(options.time, 'split.mjs'), join(root, 'time', kind)], root);
  }
}
