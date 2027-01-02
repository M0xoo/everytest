// Gets a suite ready for some tools, and runs it with one of them.
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, openSync, closeSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { cpus, tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const LIMIT = 900_000;
const LONG_LIMIT = 2_700_000;

const must = (command, args, cwd, env = process.env) => {
  const { status, error } = spawnSync(command, args, { cwd, env, stdio: ['ignore', 'inherit', 'inherit'], shell: process.platform === 'win32' }); // npm is a script there
  if (status !== 0) throw new Error(`${command} ${args.join(' ')}: ${error?.message ?? `exit code ${status}`}`);
};

const plain = (text) => text.toLowerCase().replaceAll(/&\w+;|[^a-z0-9]+/g, ' ').trim();
/** What a tool said about every test, from its JUnit report, which all of them can write. */
function verdictsOf(folder, tests, copies) {
  const cases = [];
  for (const file of readdirSync(folder, { recursive: true }).filter((file) => file.endsWith('.xml'))) {
    let group = '';
    const text = readFileSync(join(folder, file), 'utf8');
    for (const [, opened, attributes, , inside = ''] of text.matchAll(/<testsuite\b([^>]*)>|<testcase\b((?:[^>"]|"[^"]*")*?)(\/>|>([\s\S]*?)<\/testcase>)/g)) {
      const called = / name="([^"]*)"/.exec(opened ?? attributes)?.[1] ?? '';
      if (opened !== undefined) group = called;
      else cases.push({ called: ` ${plain(`${group} ${called}`)} `, passed: !/<(failure|error|skipped)\b/.test(inside) });
    }
  }
  return Object.fromEntries(tests.map((title) => {
    const own = cases.filter(({ called }) => called.includes(` ${plain(title)} `));
    return [title, own.length >= copies ? own.every(({ passed }) => passed) : null];
  }));
}

/** Why tests failed, for tools that say so in their report only. */
const failuresOf = (folder) => readdirSync(folder, { recursive: true }).filter((file) => file.endsWith('.xml'))
  .flatMap((file) => readFileSync(join(folder, file), 'utf8').match(/<(failure|error)\b[\s\S]*?<\/\1>/g) ?? []).map((text) => `\n${text.slice(0, 1500)}`).join('');

/** The long suite has the files of the short one many times, as a project has many files. */
function repeat(folder, { files, items }, copies) {
  for (const file of readdirSync(folder, { recursive: true }).filter((file) => files.test(file) && !file.includes('node_modules'))) {
    const text = readFileSync(join(folder, file), 'utf8');
    if (items) writeFileSync(join(folder, file), items(text, copies));
    else for (let copy = 2; copy <= copies; copy++) writeFileSync(join(folder, file.replace(/(\.[^/]*)$/, `-${copy}$1`)), text);
  }
}

/** `<suite>-long` is the long form of a suite. */
export async function prepare(called, choose) {
  const isLong = called.endsWith('-long');
  const name = called.replace(/-long$/, '');
  const source = join(import.meta.dirname, 'suites', name);
  const { default: suite } = await import(`./suites/${name}/suite.mjs`);
  const copies = isLong ? suite.copies : 1;
  const work = realpathSync.native(mkdtempSync(join(tmpdir(), 'bench-')));
  const effects = join(work, 'effects'); // where the apps, not the tools, write down what happened to them
  mkdirSync(effects);
  const tools = choose(suite.tools, suite);
  // Warm modes switch themselves off in CI, and colours are for people.
  const environment = { ...process.env, NO_COLOR: '1' };
  for (const variable of ['CI', 'GITHUB_ACTIONS', 'FORCE_COLOR']) delete environment[variable];

  for (const [index, tool] of tools.entries()) {
    tool.at = join(work, `${index}-${tool.name.replaceAll(/\W/g, '-').toLowerCase()}`);
    tool.cache = join(work, `cache-${index}`); // so that two builds never share a session
    cpSync(join(source, tool.folder), tool.at, { recursive: true });
    if (isLong) repeat(tool.at, tool.repeat, copies);
    if (tool.binary) tool.version = spawnSync(tool.binary, ['--version'], { encoding: 'utf8' }).stdout.trim().split(' ').at(-1);
    else if (existsSync(join(tool.at, 'package.json'))) must('npm', ['install', '--ignore-scripts', '--no-audit', '--no-fund', '--no-package-lock'], tool.at);
  }
  Object.assign(environment, await suite.prepare?.({ work, source, tools, must }));
  const servers = (suite.servers ?? []).map((script) => spawn(process.execPath, [join(source, script)], { stdio: 'inherit', env: { ...process.env, EFFECTS: effects } }));
  if (servers.length) await suite.ready();

  /** What a run did, as seen from outside the tool; null where nobody looks. */
  function effectOf() {
    if (!suite.effect) return null;
    const files = readdirSync(effects).map((file) => join(effects, file));
    const lines = (name) => (files.includes(join(effects, name)) ? readFileSync(join(effects, name), 'utf8').split('\n').filter(Boolean) : []);
    return suite.effect(lines, files).sort();
  }

  /** The browsers that opened the app, as its server saw them. */
  const browsersOf = () => {
    const file = join(effects, 'browser');
    return existsSync(file) ? [...new Set(readFileSync(file, 'utf8').trim().split('\n'))].sort() : [];
  };

  const stopSessions = () => {
    for (const { binary, cache } of tools.filter((tool) => tool.binary)) spawnSync(binary, ['stop', '--all'], { env: { ...environment, XDG_CACHE_HOME: cache } });
  };

  /** Keeps a process, with all that it starts from now on, to some processors. */
  const keepTo = (processors, { pid }) => execFileSync('taskset', ['-acp', processors.join(','), String(pid)], { stdio: ['ignore', 'ignore', 'inherit'] });

  let number = 0;
  let holder;
  let undo;
  const bench = {
    suite,
    copies,
    tools,
    /** Runs the suite once, after a pause: warm tools get ready for the next run after a run has ended. */
    async run(tool, { pause = 1000, isCounted = true, ...how }) {
      // Only one tool at a time can hold a phone, so each gets it free, and a warm one gets ready again first.
      const next = `${tools.indexOf(tool)}, ${how.warm}`;
      if (suite.isHeldByOne && holder !== next) {
        stopSessions();
        suite.free?.();
        holder = next;
        if (how.warm) await bench.run(tool, { ...how, isCounted: false });
      }
      const isSeen = suite.effect && !(isCounted && suite.isSeenOnlyInFiles);
      const report = join(work, 'reports', String(number++));
      mkdirSync(report, { recursive: true });
      const { command, env } = tool.run({ everytest: tool.binary, report, at: tool.at, isLong, browser: environment.BROWSER, ...how });
      const log = join(report, 'log');
      const written = openSync(log, 'w');
      await sleep(pause);
      await suite.reset?.();
      rmSync(effects, { recursive: true });
      mkdirSync(effects);
      if (suite.isBrowserSeen && !isCounted) writeFileSync(join(effects, 'look'), '');
      const began = performance.now();
      const child = spawn(command[0], command.slice(1), {
        cwd: tool.at, env: { ...environment, ...(tool.binary && { XDG_CACHE_HOME: tool.cache }), ...(isSeen && { EFFECTS: effects }), ...env }, stdio: ['ignore', written, written],
      });
      const timer = setTimeout(() => child.kill('SIGKILL'), isLong ? LONG_LIMIT : LIMIT);
      const code = await new Promise((done, failed) => child.on('exit', done).on('error', failed));
      const seconds = (performance.now() - began) / 1000;
      clearTimeout(timer);
      if (isSeen) await suite.look?.(effects);
      closeSync(written);
      return { seconds, code, said: () => readFileSync(log, 'utf8') + failuresOf(report), verdicts: verdictsOf(report, suite.tests, how.only ? 1 : copies), effect: isSeen ? effectOf() : null, browsers: browsersOf() };
    },
    /**
     * Gives the app's server a core of its own and the tools the others. Where Linux puts the two else decides more about
     * one test at a time than a tool does: the same build twice was up to 29 % apart, and 4 % like this.
     */
    standApart() {
      if (process.platform !== 'linux' || !suite.isServerBusy) return;
      const all = cpus().map((_, processor) => processor);
      const core = readFileSync('/sys/devices/system/cpu/cpu0/topology/thread_siblings_list', 'utf8').trim().split(',')
        .flatMap((part) => { const [from, to = from] = part.split('-').map(Number); return all.slice(from, to + 1); });
      const others = all.filter((processor) => !core.includes(processor));
      if (!others.length) return;
      for (const server of servers) keepTo(core, server);
      keepTo(others, process);
      undo = () => keepTo(all, process);
    },
    /** Breaks a test of a tool on purpose; `repair` leaves only that test to run, and `restore` all of them. */
    breakTest(tool) {
      const file = join(tool.at, tool.edit.file);
      const right = readFileSync(file, 'utf8');
      const times = isLong && tool.repeat.items ? copies : 1;
      if (right.split(tool.edit.right).length !== times + 1) throw new Error(`${tool.edit.file} should have ${tool.edit.right} once in each copy`);
      // A tool that cannot be told which test to run has it marked in the file, as its users do.
      const marked = tool.edit.only && !isLong ? right.replace(...tool.edit.only) : right;
      writeFileSync(file, marked.replace(tool.edit.right, () => tool.edit.wrong));
      return { repair: () => writeFileSync(file, marked), restore: () => writeFileSync(file, right) };
    },
    end() {
      undo?.();
      stopSessions();
      for (const server of servers) server.kill();
      suite.end?.();
      rmSync(work, { recursive: true, force: true, maxRetries: 10 }); // Windows holds files of a program that just ended
    },
  };
  return bench;
}
