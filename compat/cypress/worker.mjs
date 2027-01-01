// Runs the test files of a Cypress project. They run in the browser, next to the page; this is their way to Node.
import { spawnSync } from 'node:child_process';
import { existsSync, globSync, mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, dirname, extname, join, matchesGlob, relative, resolve, sep } from 'node:path';
// The next two are those of `compat/playwright`, which lie here when it runs.
import { Connection } from '../connection.mjs';
import '../loader.mjs';
import { runtime } from './assemble.mjs';
import { keepPicture, Tab } from './browser.mjs';
import { serveComponents } from './components.mjs';
import { readFixture, readForTest, request, runProgram, runTask, writeForTest } from './node.mjs';
import { placeOf, snippetAt } from './places.mjs';
import { loadProject } from './project.mjs';
import { Runner } from './reporter.mjs';

let connection;
let project;
let tab = null;
/** The server of component tests. */
let components = null;
/** By file: its script, and the modules in it. */
const bundled = new Map();
const scripts = new Map();
const sharedSessions = new Map();
/** By file: how many `describe` there are. */
const suites = new Map();
const totals = { totalTests: 0, totalPassed: 0, totalFailed: 0, totalPending: 0, totalSkipped: 0, runs: [], startedTestsAt: new Date().toISOString() };

// --- scripts ---

/** Puts files together with what they import: with the project's own means where it has some, otherwise with ours. */
const bundle = async (files) => {
  if (project.config.testingType === 'component') {
    components ??= await serveComponents(project, specFiles(), specFiles().map(specOf));
    Object.assign(project.config, { baseUrl: components.origin, devServerPublicPathRoute: components.base, ...(project.support && { supportFile: project.support }) });
    await components.add(files);
    return;
  }
  const wanted = files.filter((file) => !bundled.has(file));
  if (!wanted.length) return;
  const own = project.handlers.get('file:preprocessor');
  if (own) {
    for (const file of wanted) {
      const outputPath = join(tmpdir(), `everytest-${process.pid}`, `${relative(project.root, file).replace(/[/\\]/g, '-')}.js`);
      const made = await own({ filePath: file, outputPath, shouldWatch: false, on() {}, once() {}, emit() {} });
      keep(file, readFileSync(made ?? file, 'utf8'), []);
    }
    return;
  }
  const output = mkdtempSync(join(tmpdir(), 'everytest-cypress-'));
  try {
    const { status, stderr } = spawnSync(process.env.EVERYTEST_EXECUTABLE, ['for-cypress', output, ...wanted], { encoding: 'utf8' });
    if (status !== 0) throw new Error(stderr.trim() || 'the test files could not be read');
    const index = JSON.parse(readFileSync(join(output, 'index.json'), 'utf8'));
    for (const [file, { script, modules }] of Object.entries(index)) keep(file, readFileSync(join(output, script), 'utf8'), modules);
  } finally {
    rmSync(output, { recursive: true, force: true });
  }
};
const keep = (file, text, modules) => {
  const name = `${scripts.size}-${basename(file).replace(/[^\w.-]/g, '_').replace(/\.[^.]+$/, '')}.js`;
  scripts.set(name, modules);
  bundled.set(file, { name, text });
};
const scriptsFor = (files) => new Map([['runtime.js', runtimeText()], ...files.map((file) => [bundled.get(file).name, bundled.get(file).text])]);
let runtimeKept;
const runtimeText = () => (runtimeKept ??= runtime());

const ENDINGS = ['', ...['.js', '.ts', '.tsx', '.jsx', '.mjs', '.cjs', '.json'].flatMap((ending) => [ending, `/index${ending}`])];
/** The file that a test file means with this name. */
const whereIs = (name, from) => {
  if (!/^[./]/.test(name)) return createRequire(from).resolve(name);
  const found = ENDINGS.map((ending) => resolve(dirname(from), `${name}${ending}`)).find((path) => statSync(path, { throwIfNoEntry: false })?.isFile());
  if (!found) throw new Error(`Cannot find module '${name}', which ${relative(project.root, from)} wants to have in \`cy.origin()\``);
  return found;
};

// --- what a page is told ---

const HIDDEN = ['env', 'e2e', 'component', 'devServer', 'setupNodeEvents'];
const originOf = () => {
  const { baseUrl } = project.config;
  return baseUrl ? new URL(baseUrl).origin : 'http://localhost:4599';
};
/** Windows knows two ways to write a path. */
const inSlashes = (path) => path.replaceAll(sep, '/');
const specOf = (file) => {
  const local = relative(project.root, file);
  const name = basename(file);
  return { name, relative: local, relativeToCommonRoot: inSlashes(relative(commonFolder(), file)), absolute: inSlashes(file), fileName: name.replace(/\..*$/, ''), fileExtension: extname(file), baseName: name, specFileExtension: name.slice(name.indexOf('.')), specType: project.config.testingType === 'component' ? 'component' : 'integration' };
};
/** Pages are files of the project when it names no server. Cypress names them without their drive. */
const filesOf = ({ config }) => (config.baseUrl ? null : { origin: originOf(), folder: config.fileServerFolder, shown: inSlashes(config.fileServerFolder.replace(/^[A-Z]:/i, '')) });
const givenFor = (file, resumed = null, { keepAfter = null, follows = false, isTriedOut = false } = {}) => {
  const { config, major, version } = project;
  const isReported = Boolean(project.Reporter);
  const values = Object.fromEntries(Object.entries(config).filter(([name, value]) => !HIDDEN.includes(name) && typeof value !== 'function'));
  if (major < 16) values.env = config.env;
  if (resumed?.values) Object.assign(values, Object.fromEntries(Object.entries(resumed.values).filter(([, value]) => value)));
  const browserVersion = tab.version;
  const browser = { name: 'chrome', family: 'chromium', channel: 'stable', displayName: 'Chrome', version: browserVersion, majorVersion: String(Number.parseInt(browserVersion, 10)), path: '', isHeadless: !project.headed, isHeaded: Boolean(project.headed) };
  return { config: values, files: filesOf(project), major, version, spec: file ? specOf(file) : null, browser, platform: config.platform, arch: config.arch, resumed, keepAfter, follows, isTriedOut, isReported, component: components?.given };
};

const openTab = async (heard) => {
  tab = await Tab.open(connection, { ...project.config, major: project.major, headed: project.headed }, heard);
  if (filesOf(project)) await tab.serve(filesOf(project));
};

// --- secrets ---

const hidden = new Set();
const hide = (values) => {
  const more = values.filter((value) => !hidden.has(value));
  for (const value of more) hidden.add(value);
  if (more.length) connection.send({ secrets: more });
};
/** Every text and number in a value, with its name. */
const textsIn = (value, name = '') =>
  value && typeof value === 'object' ? Object.entries(value).flatMap(([key, one]) => textsIn(one, Array.isArray(value) ? name : key)) : ['string', 'number'].includes(typeof value) ? [[name, String(value)]] : [];
const isSecret = (name) => /(password|passwd|passphrase|secret|token|(api|access|private)[_-]?key)$/i.test(name);

// --- errors ---

const whereIn = (stack) => (components ? components.placeOf(stack) : placeOf(stack, scripts));
const describeError = ({ name, message, stack, place }, file) => {
  const location = whereIn(place) ?? whereIn(stack);
  return { message: name ? `${name}: ${message}` : String(message), location: location ?? (file ? { file, line: 1, column: 1 } : null), snippet: location ? snippetAt(location) : null };
};
const ownError = (error, file = null) => ({ message: String(error?.message ?? error), location: file ? { file, line: 1, column: 1 } : null, snippet: null });

// --- finding tests ---

const specFiles = () => {
  const { specPattern, excludeSpecPattern } = project.config;
  const excluded = [excludeSpecPattern, project.others].flat().filter(Boolean);
  const isExcluded = (path) => excluded.some((pattern) => matchesGlob(path, pattern) || matchesGlob(basename(path), pattern));
  const found = [specPattern].flat().flatMap((pattern) => globSync(pattern, { cwd: project.root }));
  const all = [...new Set(found)].filter((path) => !isExcluded(path) && !path.split(sep).includes('node_modules')).sort().map((path) => join(project.root, path));
  return project.specs ? all.filter((path) => project.specs.some((spec) => path === spec || matchesGlob(path, spec))) : all;
};
const selects = ({ file }, path) =>
  [path, inSlashes(path)].some((spelled) => {
    if (spelled.includes(file)) return true;
    try {
      return new RegExp(file, 'i').test(spelled);
    } catch {
      return false;
    }
  });

/** Stands for the tests of a file that could not be read. */
const UNREAD = 1e9;

const collectAll = async ({ filters, grep, grepInvert, grep_invert: invert = grepInvert }) => {
  const files = project.live ? [project.live] : specFiles().filter((path) => !filters.length || filters.some((filter) => selects(filter, path)));
  const { support } = project;
  const tests = [];
  const errors = [];
  const declared = {};
  if (!files.length) return { tests, errors, has_only: false };
  await bundle([...(support ? [support] : []), ...files]);
  try {
    await openTab(() => {});
  } catch (error) {
    // Each file says so, as nobody knows its tests.
    const title = `EveryTest could not open a page to read this file: ${error.message.split('\n').map((line) => line.trim()).filter(Boolean).join(' ')}`;
    const unread = files.map((file) => ({ project: 0, file, index: UNREAD, titles: [title], suites: [], all_tags: [], line: 1, column: 1, only: false, timeout: 0, group: `0:${file}`, is_divisible: false, serial: null, retries: 0 }));
    return { tests: unread, errors, has_only: false, declared: Object.fromEntries(files.map((file) => [file, 1])) };
  }
  try {
    await tab.show(originOf(), scriptsFor([]), givenFor(null));
    for (const path of files) {
      const parts = components ? [] : [...(support ? [support] : []), path].map((file) => bundled.get(file));
      for (const { name, text } of parts) tab.add(name, text);
      const list = JSON.parse(await tab.evaluate(`(async () => { __everytest_forget(${JSON.stringify(specOf(path))}); for (const src of ${JSON.stringify(parts.map(({ name }) => `/__everytest/${name}`))}) await new Promise((next) => document.body.append(Object.assign(document.createElement('script'), { src, onload: next, onerror: next })));${components ? ` await __everytest_open(${JSON.stringify(specOf(path))});` : ''} return __everytest_list(); })()`));
      // The other files run all the same, and this one fails as a whole.
      if (list.errors.length) Object.assign(list, { only: false, tests: [{ titles: ['An uncaught error was detected outside of a test'], written: null, suites: [] }] });
      suites.set(path, new Set(list.tests.flatMap(({ titles }) => titles.slice(0, -1).map((_, index) => JSON.stringify(titles.slice(0, index + 1))))).size);
      declared[path] = list.tests.length;
      const local = relative(project.root, path);
      for (const [index, { titles, written, suites: around }] of list.tests.entries()) {
        const at = (place) => {
          const { line, column } = whereIn(place) ?? { line: 1, column: 1 };
          return { line, column };
        };
        const { line, column } = at(written);
        const full = [local, ...titles].join(' ');
        if (filters.length && !filters.some((filter) => selects(filter, path) && (!filter.line || filter.line === line))) continue;
        if (grep && !new RegExp(grep).test(full)) continue;
        if (invert && new RegExp(invert).test(full)) continue;
        tests.push({ project: 0, file: path, index, titles, suites: around.map((suite) => ({ title: suite.title, ...at(suite.written) })), all_tags: titles.join(' ').match(/@\S+/g) ?? [], line, column, only: list.only, timeout: 0, group: `0:${path}`, is_divisible: false, serial: null, retries: 0 });
      }
    }
  } finally {
    await tab.close();
    tab = null;
  }
  // `only` counts within its file here, not for all of them.
  return { tests, errors, has_only: false, declared };
};

// --- running tests ---

const told = async (event, ...given) => project.handlers.get(event)?.(...given);

/** The page tells the time of day, a timeline begins with its test. */
const sinceBegin = (steps, began) =>
  steps.map((step) => ({
    ...step,
    start: Math.max(0, step.start - began),
    duration: step.unfinished ? Math.max(0, performance.timeOrigin + performance.now() - step.start) : step.duration,
    steps: sinceBegin(step.steps, began),
  }));

/** Answers which tests still have to run, in a page of their own. */
const runFile = async ({ file, tests, keep: mayKeep, follow }) => {
  const { support, config } = project;
  const spec = specOf(file);
  const isTriedOut = mayKeep && file === project.live;
  const chosen = tests.map(({ index }) => index);
  const left = new Set(chosen);
  const begun = new Map();
  const seen = [];
  /** What the project's reporter listens to. */
  let runner = null;
  /** What the application showed when the test failed. */
  let shown = null;
  let finish;
  const over = new Promise((resolve, reject) => (finish = { resolve, reject }));
  await bundle([...(support ? [support] : []), file]);

  const begin = (index) => {
    if (begun.has(index)) return;
    begun.set(index, performance.now());
    running = index;
    connection.send({ begin: { index } });
  };
  /** The test that runs now, for those who watch. */
  let running = null;
  const sinceItBegan = (time) => Math.max(0, time - performance.timeOrigin - begun.get(running));
  let lastPicture = null;
  let isDrawing = false;
  const glance = async () => {
    if (running === null || isDrawing) return;
    isDrawing = true;
    const index = running;
    const at = performance.now() - begun.get(index);
    const picture = await tab?.glance().catch(() => null);
    isDrawing = false;
    if (!picture || picture === lastPicture || running !== index) return;
    lastPicture = picture;
    connection.send({ screen: { index, at, picture } });
  };
  const resultOf = (index, status, errors, steps, more) => {
    const result = { index, status, duration: performance.now() - begun.get(index), errors: errors.map((error) => describeError(error, file)), steps: sinceBegin(steps, performance.timeOrigin + begun.get(index)), page_errors: [], page: status === 'failed' || isTriedOut ? shown : null, is_told: follow.steps, ...more };
    shown = null;
    running = null;
    return result;
  };
  const tell = (index, status, errors, steps, more) => {
    begin(index);
    connection.send({ end: resultOf(index, status, errors, steps, more) });
  };
  /** Is told how a test went that was carried on. */
  let carried = null;
  const answer = (index, status, errors, steps, { problem, stuck, repeated }, kept) => {
    carried?.({ problem, stuck, repeated, result: problem ? null : resultOf(index, status, errors, steps, { kept }) });
    carried = null;
  };
  const end = (index, status, errors = [], state = status, steps = [], kept = false) => {
    if (!left.delete(index)) return;
    tell(index, status, errors, steps, { kept });
    seen.push({ index, state });
  };
  /** How often each test has failed and was tried again. */
  const failures = new Map();
  const again = ({ index, errors, steps }) => {
    tell(index, 'failed', errors, steps, { tries_again: true });
    failures.set(index, (failures.get(index) ?? 0) + 1);
    begun.delete(index);
    begin(index);
  };
  const load = async (origin, resumed) => {
    await tab.show(origin, scriptsFor(components ? [] : [...(support ? [support] : []), file]), givenFor(file, resumed, { keepAfter: mayKeep && !isTriedOut ? project.keepAfter : null, follows: follow.steps, isTriedOut }));
    if (components) await tab.evaluate(`__everytest_open(${JSON.stringify(spec)})`);
    await tab.send('Runtime.evaluate', { expression: `__everytest_run(${JSON.stringify(chosen)})` });
  };
  const says = {
    begin: ({ index }) => begin(index),
    end: ({ index, errors, steps, outcome }) => {
      const status = errors.length ? 'failed' : 'passed';
      if (carried && outcome) answer(index, status, errors, steps, outcome, false);
      else end(index, status, errors, undefined, steps);
    },
    held: ({ index, errors, steps, outcome, isWorth }) => {
      if (isTriedOut) outcome = carried && { problem: null, stuck: false, repeated: null };
      const status = errors.length ? 'failed' : 'passed';
      if (outcome) return answer(index, status, errors, steps, outcome, isWorth);
      end(index, status, errors, undefined, steps, true);
      stopped = { file, index, letGo, goOn };
      held.resolve();
    },
    again,
    secrets: ({ values }) => hide(values),
    log: ({ text }) => isTriedOut && console.log(text),
    stepBegan: ({ start, ...step }) => {
      if (running !== null) connection.send({ step_began: { index: running, start: sinceItBegan(start), ...step } });
    },
    stepEnded: (step) => {
      if (running === null) return;
      connection.send({ step_ended: { index: running, ...step } });
      if (follow.pictures) glance();
    },
    skip: ({ index }) => (carried ? answer(index, 'skipped', [], [], { problem: null, stuck: false, repeated: null }, false) : end(index, 'skipped', [], 'pending')),
    leave: ({ index }) => end(index, 'skipped'),
    reported({ tree, ...heard }) {
      try {
        if (tree) runner ??= new Runner(project.Reporter, config.reporterOptions, tree, relative(project.root, file));
        else runner?.hear(heard);
      } catch (error) {
        finish.reject(reporterFailed(error));
      }
    },
    broken({ errors }) {
      const why = /^[^]*Failed to fetch dynamically imported module/.test(errors[0].message) && components?.why();
      if (why) errors[0].message += `\n\n${why}`;
      answer(0, 'failed', [], [], { problem: errors[0].message, stuck: false, repeated: null }, false);
      const [first, ...others] = [...left];
      if (project.Reporter && first !== undefined) {
        if (!runner) says.reported({ tree: { title: '', suites: [], tests: [{ index: first, title: 'An uncaught error was detected outside of a test', body: '' }] } });
        for (const event of ['fail', 'test end']) runner?.hear({ event, test: first, error: errors[0], state: 'failed', duration: 0, attempt: 0 });
      }
      if (first !== undefined) end(first, 'failed', errors);
      for (const index of others) end(index, 'skipped');
      finish.resolve();
    },
    over: () => finish.resolve(),
  };
  const picture = async (given) => {
    const details = await keepPicture(tab, { folder: config.screenshotsFolder, spec: relative(commonFolder(), file), ...given });
    const changed = await told('after:screenshot', details);
    return changed && typeof changed === 'object' ? { ...details, ...changed } : details;
  };
  const asked = {
    move: ({ origin, ...resumed }) => {
      load(origin, resumed).catch(finish.reject);
    },
    /** Files that a callback of `cy.origin` wants to have there. */
    requireFor: async ({ names }) => {
      const paths = names.map((name) => whereIs(name, file));
      await bundle(paths);
      return Object.fromEntries(
        names.map((name, index) => {
          const { name: script, text } = bundled.get(paths[index]);
          tab.add(script, text);
          return [name, script];
        }),
      );
    },
    task: (given) => runTask(project, given),
    exec: (given) => runProgram(project, given),
    readFile: (given) => readForTest(project, given),
    writeFile: (given) => writeForTest(project, given),
    fixture: (given) => readFixture(project, given),
    request: (given) => request(tab.jar, tab.userAgent, { ...given, major: project.major, files: filesOf(project) }),
    env: ({ names }) => {
      const values = Object.fromEntries(names.map((name) => [name, config.env[name]]));
      // They are meant to stay private, but an address alone tells a reader where the test was.
      hide(textsIn(values).map(([, text]) => text).filter((text) => !/^https?:\/\/[^@?]*$/.test(text)));
      return values;
    },
    screenshot: picture,
    failed: async ({ titles, attempt, view, hasPicture }) => {
      if (view) shown = await tab.view(view.missing);
      if (hasPicture) await picture({ titles, attempt, isFailure: true, clip: { x: 0, y: 0, width: tab.width, height: tab.height } });
    },
    sharedSession: ({ key, session, clear }) => {
      if (clear) sharedSessions.clear();
      else if (session) sharedSessions.set(key, session);
      else return sharedSessions.get(key) ?? null;
    },
  };
  const heard = async ({ id, name, given }, contextId) => {
    if (id === undefined) return says[name]?.(given);
    try {
      const answer = asked[name] ?? tab.asked[name];
      if (!answer) throw new Error(`the worker does not know "${name}"`);
      tab.tell({ id, value: (await answer(given, contextId)) ?? null }, contextId);
    } catch (error) {
      tab?.tell({ id, error: { message: error.message } }, contextId);
    }
  };

  const startedAt = new Date();
  await told('before:spec', spec);
  try {
    await openTab(heard);
  } catch (error) {
    const [first, ...others] = tests;
    end(first.index, 'failed', [{ message: `EveryTest could not open a page to run the test in: ${error.message}` }]);
    return others;
  }
  tab.lost = (why) => says.broken({ errors: [{ message: `EveryTest lost the page that runs the tests: ${why}.` }] });
  const held = Promise.withResolvers();
  const goOn = (hasTestChanged, wanted) =>
    new Promise((resolve, reject) => {
      follow = wanted;
      carried = resolve;
      begun.set(chosen[0], performance.now());
      running = chosen[0];
      tab.evaluate(isTriedOut ? `__everytest_try_next(${chosen[0]})` : `__everytest_carry_on(${chosen[0]}, ${hasTestChanged}, ${wanted.steps})`).then((problem) => problem && resolve({ problem }), reject);
    });
  const watching = follow.pictures ? setInterval(glance, 250) : null;
  const close = async () => {
    clearInterval(watching);
    await tab.close();
    tab = null;
  };
  const letGo = async () => {
    try {
      await tab.evaluate('__everytest_let_go()');
      await over;
    } finally {
      await close();
    }
    await finished();
  };
  let isOpen = false;
  try {
    await load(originOf(), null);
    await Promise.race([over, held.promise]);
    isOpen = stopped !== null;
  } finally {
    if (!isOpen) await close();
  }
  if (!isOpen) await finished();
  return [];

  async function ended() {
    try {
      return await runner?.end();
    } catch (error) {
      throw reporterFailed(error);
    }
  }
  async function finished() {
    const count = (state) => seen.filter((one) => one.state === state).length;
    const endedAt = new Date();
    const stats = { duration: endedAt - startedAt, endedAt: endedAt.toISOString(), failures: count('failed'), passes: count('passed'), pending: count('pending'), skipped: count('skipped'), startedAt: startedAt.toISOString(), suites: suites.get(file) ?? 0, tests: seen.length };
    const results = { stats, spec, tests: seen.map(({ index, state }) => ({ state, attempts: [...Array(failures.get(index) ?? 0).fill({ state: 'failed' }), { state }] })), error: null, video: null, screenshots: [], reporter: config.reporter, reporterStats: (await ended()) ?? null };
    await told('after:spec', spec, results);
    totals.runs.push(results);
    totals.totalTests += stats.tests;
    totals.totalPassed += stats.passes;
    totals.totalFailed += stats.failures;
    totals.totalPending += stats.pending;
    totals.totalSkipped += stats.skipped;
  }
};

const reporterFailed = (error) => new Error(`The reporter ${typeof project.config.reporter === 'string' ? project.config.reporter : 'of the config'} failed: ${error?.stack ?? error}`);

// --- carrying on ---

/** The test that failed and was kept, with its page still open. */
let stopped = null;
/** The files that say how the project runs, as they were. */
const settings = new Map();
const contentOf = (path) => (existsSync(path) ? readFileSync(path, 'utf8') : null);
const withoutMap = (text) => text.replace(/^\/\/# sourceMappingURL=.*$/gm, '');

/** Steps that are tried out and cannot be read. What was open stays so. */
const notRead = (error) => ({ result: { index: stopped.index, status: 'failed', duration: 0, errors: [ownError(error)], steps: [], page_errors: [], kept: true } });

const carryOn = async (follow) => {
  const { file, index } = stopped;
  const { support } = project;
  const other = [...settings].find(([path, text]) => contentOf(path) !== text);
  if (other) return { problem: `${relative(project.root, other[0])} changed` };
  if (components) {
    if (!components.again) return { problem: 'component tests with a `devServer` of their own are not carried on yet' };
    const isLive = file === project.live;
    const made = await components.again(file);
    if (made.error) return isLive ? notRead(made.error) : { problem: `the test file no longer loads: ${made.error.message}` };
    if (made.problem) return made;
    if (made.isSame && !isLive) return { problem: 'nothing in the test changed' };
    const read = JSON.parse(await tab.evaluate(`__everytest_read_again(${index}, ${JSON.stringify(made.address)})`));
    if (isLive) return read.error ? notRead(new Error(read.error)) : stopped.goOn(true, follow);
    if (read.error) return { problem: `the test file no longer loads: ${read.error}` };
    if (read.now === null || !made.isElsewhereSame(read)) return { problem: `${relative(project.root, file)} changed outside of this test` };
    return stopped.goOn(true, follow);
  }
  const files = [...(support ? [support] : []), file];
  const before = files.map((path) => bundled.get(path));
  files.forEach((path) => bundled.delete(path));
  try {
    await bundle(files);
  } catch (error) {
    if (file === project.live) return notRead(error);
    return { problem: `the test file no longer loads: ${error.message}` };
  }
  const now = files.map((path) => bundled.get(path));
  const [old, text] = [before, now].map((all) => all.map((one) => withoutMap(one?.text ?? '')));
  if (support && file !== project.live && old[0] !== text[0]) return { problem: `${relative(project.root, support)}, or a file it imports, changed` };
  for (const one of now) tab.add(one.name, one.text);
  const read = JSON.parse(await tab.evaluate(`__everytest_read_again(${index}, ${JSON.stringify(now.map(({ name }) => `/__everytest/${name}`))})`));
  if (read.error && file === project.live) return notRead(new Error(read.error));
  if (file === project.live) return stopped.goOn(true, follow);
  if (read.error) return { problem: `the test file no longer loads: ${read.error}` };
  const hasTestChanged = old.at(-1) !== text.at(-1);
  // Hooks and helpers have already run as they were.
  if (read.now === null || old.at(-1).replace(read.before, '') !== text.at(-1).replace(read.now, '')) return { problem: `${relative(project.root, file)}, or a file it imports, changed outside of this test` };
  return stopped.goOn(hasTestChanged, follow);
};

/** The folder that all test files are in, as pictures are kept below it. */
let common;
const commonFolder = () => {
  if (common) return common;
  const folders = specFiles().map((path) => path.split(sep).slice(0, -1));
  const [first = []] = folders;
  let depth = 0;
  while (depth < first.length && folders.every((one) => one[depth] === first[depth])) depth++;
  return (common = first.slice(0, depth).join(sep) || project.root);
};

const HANDLERS = {
  async start({ config: path, overrides, keep_after: keepAfter, live, env, worker_index, parallel_index }) {
    for (const name of Object.keys(process.env)) if (!(name in env) && name !== 'EVERYTEST_EXECUTABLE') delete process.env[name];
    Object.assign(process.env, env, { TEST_WORKER_INDEX: String(worker_index), TEST_PARALLEL_INDEX: String(parallel_index) });
    const { retries, reporter = null, maxFailures = 0, globalTimeout = 0, workers = 1, shard = null, forbidOnly = false, failOnFlakyTests = false, quiet = false, use } = overrides ?? {};
    project = await loadProject(path ?? undefined, process.cwd(), retries === undefined ? {} : { retries }, overrides?.cypress);
    Object.assign(project, { keepAfter, live });
    for (const path of [project.path, join(project.root, 'cypress.env.json')]) if (path) settings.set(path, contentOf(path));
    project.headed = use?.headless === false;
    hide(textsIn(project.config.env).filter(([name]) => isSecret(name)).map(([, text]) => text));
    connection.send({
      ready: {
        root: project.root, workers: String(workers), forbid_only: forbidOnly, max_failures: maxFailures, shard, global_timeout: globalTimeout, fail_on_flaky_tests: failOnFlakyTests, quiet, test_root: project.root, reporter, described: {},
        global_setup: project.handlers.has('before:run'), global_teardown: project.handlers.has('after:run'), web_servers: [], projects: [{ name: '', dependencies: [], teardown: null, browser: 'chromium' }], settled: null,
      },
    });
  },
  async collect(asked) {
    connection.send({ collected: await collectAll(asked) });
  },
  async run(group) {
    const [first] = group.tests;
    let remaining = [];
    try {
      if (first.index === UNREAD) throw new Error('EveryTest could not open a page to read this file.');
      remaining = await runFile(group);
    } catch (error) {
      connection.send({ end: { index: first.index, status: 'failed', duration: 0, errors: [ownError(error, group.file)], steps: [], page_errors: [], page: null } });
    }
    connection.send({ done: { remaining, failed: remaining.length > 0, kept: stopped !== null } });
  },
  async carry_on({ follow }) {
    const outcome = await carryOn(follow).catch((error) => ({ problem: error.message }));
    connection.send({ carried_on: { problem: null, result: null, stuck: false, repeated: null, ...outcome } });
  },
  async global({ stage }) {
    const { config } = project;
    if (stage === 'globalSetup') await told('before:run', { config, specs: specFiles().map(specOf), specPattern: config.specPattern, browser: { name: 'chrome', family: 'chromium' }, system: { osName: config.platform, osVersion: '' }, cypressVersion: project.version });
    else await told('after:run', { ...totals, endedTestsAt: new Date().toISOString(), config, cypressVersion: project.version, status: 'finished' });
    connection.send({ global_done: { env: { ...process.env } } });
  },
  async stop() {
    await stopped?.letGo().catch((error) => console.error(error.message));
    process.exit(0);
  },
};

process.on('uncaughtException', (error) => {
  console.error(error);
  process.exit(1);
});

connection = await Connection.open(process.argv[2]);
let queue = Promise.resolve();
connection.onmessage = (message) => {
  const [[kind, payload]] = Object.entries(message);
  queue = queue.then(() => HANDLERS[kind]?.(payload)).catch((error) => connection.send({ broken: ownError(error) }));
};
