// Runs test files. The engine decides what runs here and when.
import { readdirSync, readFileSync } from 'node:fs';
import { enableCompileCache } from 'node:module';
import { basename, join, relative } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import './loader.mjs';
import { loadConfig, matchesAny } from './config.mjs';
import { Connection } from './connection.mjs';
import { current, record, trimStack } from './current.mjs';
import { FixturePool, parameterNames, requestDefaults, resolveFixtures } from './fixtures.mjs';
import { collect, Skipped, Suite } from './registry.mjs';

enableCompileCache();

const files = new Map();
let workerPool = new FixturePool('worker');

// --- finding tests ---

function* walk(directory) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (entry.name === 'node_modules' || entry.name.startsWith('.git')) continue;
    const path = join(directory, entry.name);
    if (entry.isDirectory()) yield* walk(path);
    else yield path;
  }
}

async function loadFile(path) {
  if (!files.has(path)) {
    const root = new Suite('', null);
    await collect(root, () => import(pathToFileURL(path).href));
    files.set(path, root);
  }
  return files.get(path);
}

/** Tests in the order they run; ids stay the same in every worker that loads the file. */
function* testsIn(suite) {
  for (const child of suite.children) {
    if (child instanceof Suite) yield* testsIn(child);
    else yield child;
  }
}

const titlesOf = (test) => [...test.suite.path.map((suite) => suite.title), test.title].filter(Boolean);
const inherited = (test, key) => test.suite.path.findLast((suite) => suite[key] !== undefined)?.[key];
const isOnly = (test) => test.only || test.suite.path.some((suite) => suite.only);

/** Tests that must stay together and in order: a file, unless it runs in parallel. */
function groupOf(test, project, index) {
  const serial = test.suite.path.find((suite) => suite.mode === 'serial');
  if (serial) return { key: `serial:${serial.path.length}:${titlesOf({ suite: serial, title: '' }).join('>')}`, serial: true };
  const mode = inherited(test, 'mode');
  const parallel = mode === 'parallel' || (mode === undefined && project.fullyParallel);
  return { key: parallel ? `test:${index}` : 'file', serial: false };
}

async function collectAll({ filters, grep, grepInvert }) {
  const { config } = current;
  const tests = [];
  const errors = [];
  for (const [projectIndex, project] of config.projects.entries()) {
    for (const path of [...walk(project.testDir)].sort()) {
      const local = relative(config.root, path);
      if (!matchesAny(project.testMatch, path) || matchesAny(project.testIgnore, path)) continue;
      if (filters.length && !filters.some(({ file }) => local.includes(file) || path.includes(file))) continue;
      let suite;
      try {
        suite = await loadFile(path);
      } catch (error) {
        errors.push({ file: path, ...describeError(error, path) });
        continue;
      }
      for (const [index, test] of [...testsIn(suite)].entries()) {
        const titles = titlesOf(test);
        const full = [project.name, local, ...titles].join(' ');
        const lines = filters.filter(({ file, line }) => line && local.includes(file)).map(({ line }) => line);
        if (lines.length && !lines.includes(test.line)) continue;
        if (project.grep.length && !matchesAny(project.grep, full)) continue;
        if (project.grepInvert.length && matchesAny(project.grepInvert, full)) continue;
        if (grep && !new RegExp(grep).test(full)) continue;
        if (grepInvert && new RegExp(grepInvert).test(full)) continue;
        const { key, serial } = groupOf(test, project, index);
        tests.push({
          project: projectIndex, file: path, index, titles, line: test.line, only: isOnly(test),
          group: `${projectIndex}:${path}:${key}`, serial, retries: inherited(test, 'retries') ?? project.retries,
        });
      }
    }
  }
  const chosen = tests.some((test) => test.only) ? tests.filter((test) => test.only) : tests;
  return { tests: chosen, errors, has_only: chosen !== tests };
}

// --- errors ---

function describeError(error, file) {
  const failure = error instanceof Error ? error : new Error(`thrown: ${error}`);
  const stack = String(failure.stack ?? '');
  const url = pathToFileURL(file).href;
  const frame = stack.split('\n').find((line) => line.includes(url) || line.includes(file)) ?? stack.split('\n').find((line) => /file:.*:\d+:\d+/.test(line) && !line.includes('node_modules'));
  const [, where, line, column] = /((?:file:\/\/)?\/[^():]*):(\d+):(\d+)/.exec(frame ?? '') ?? [];
  const path = where?.startsWith('file:') ? fileURLToPath(where) : where;
  return {
    message: failure.message || failure.name,
    location: path ? { file: path, line: Number(line), column: Number(column) } : null,
    snippet: path ? snippet(path, Number(line), Number(column)) : null,
  };
}

function snippet(path, line, column) {
  try {
    const lines = readFileSync(path, 'utf8').split('\n');
    const from = Math.max(1, line - 2);
    return lines
      .slice(from - 1, line + 1)
      .flatMap((text, i) => {
        const number = from + i;
        const shown = `${number === line ? '>' : ' '} ${String(number).padStart(4)} | ${text}`;
        return number === line ? [shown, `       | ${' '.repeat(column - 1)}^`] : [shown];
      })
      .join('\n');
  } catch {
    return null;
  }
}

// --- running one test ---

class RunningTest {
  steps = [];
  softErrors = [];
  errorSources = [];
  annotations = [];
  startedAt = Date.now();
  expected = 'passed';
  #timer;
  #expire;

  constructor(test, project, file, attempt) {
    this.test = test;
    this.limit = inherited(test, 'timeout') ?? project.timeout;
    this.expired = new Promise((_, reject) => (this.#expire = reject));
    this.expired.catch(() => {});
    this.setTimeout(this.limit);
    const running = this;
    const slug = `${basename(file)}-${titlesOf(test).join('-')}`.replace(/[^\w]+/g, '-').slice(0, 100);
    this.info = {
      title: test.title, titlePath: [relative(project.testDir, file), ...titlesOf(test)], file, line: test.line, column: test.column,
      retry: attempt, project, config: current.config, workerIndex: current.workerIndex, parallelIndex: current.parallelIndex,
      annotations: this.annotations, attachments: [], errors: this.softErrors, outputDir: join(project.outputDir, slug), snapshotSuffix: '',
      outputPath: (...parts) => join(project.outputDir, slug, ...parts),
      attach: async (name, options = {}) => void this.info.attachments.push({ name, ...options }),
      get timeout() {
        return running.limit;
      },
      status: undefined, expectedStatus: 'passed', duration: 0,
      setTimeout: (timeout) => this.setTimeout(timeout),
      skip: (...args) => this.#annotateIf('skip', args),
      fixme: (...args) => this.#annotateIf('fixme', args),
      fail: (...args) => this.#annotateIf('fail', args),
      slow: (...args) => this.#annotateIf('slow', args),
    };
  }

  #annotateIf(type, [condition = true, description]) {
    if (condition) this.annotate(type, description);
  }

  annotate(type, description) {
    this.annotations.push({ type, description });
    if (type === 'skip' || type === 'fixme') throw new Skipped(description ?? '');
    if (type === 'fail') this.expected = 'failed';
    if (type === 'slow') this.setTimeout(this.limit * 3);
  }

  /** Restarts the clock from the beginning of the test with a new limit. */
  setTimeout(limit) {
    this.limit = limit;
    this.deadline = limit ? this.startedAt + limit : Infinity;
    clearTimeout(this.#timer);
    if (!limit) return;
    // Calls into the engine give up at the deadline and say why, so let them speak first.
    this.#timer = setTimeout(() => this.#expire(new Error(`Test timeout of ${this.limit}ms exceeded`)), Math.max(0, this.deadline - Date.now()) + 100);
  }

  finish() {
    clearTimeout(this.#timer);
  }
}

async function runTest(test, file, project, attempt, beforeAll) {
  const running = (current.test = new RunningTest(test, project, file, attempt));
  const table = resolveFixtures(test.layers, project.use, test.suite.path.flatMap((suite) => suite.uses));
  current.requestDefaults = requestDefaults(table);
  const pool = new FixturePool('test', workerPool);
  const errors = [];
  let skipped = false;
  const attemptTo = async (run) => {
    try {
      await Promise.race([run(), running.expired]);
      return true;
    } catch (error) {
      if (error instanceof Skipped) skipped = true;
      else errors.push(error);
      return false;
    }
  };
  const call = async (hook, layers = test.layers) => {
    const visible = layers === test.layers ? table : resolveFixtures(layers, project.use, test.suite.path.flatMap((suite) => suite.uses));
    return hook(await pool.values(parameterNames(hook), visible, running.info), running.info);
  };

  const ready = await attemptTo(async () => {
    for (const { type, description } of [...test.suite.path.flatMap((suite) => suite.annotations), ...test.annotations]) {
      if (['skip', 'fixme', 'fail', 'slow'].includes(type)) running.annotate(type, description);
    }
    for (const { type, condition, description, layers } of test.suite.path.flatMap((suite) => suite.conditions)) {
      if (await call(condition, layers)) running.annotate(type, description);
    }
    await beforeAll();
    await pool.setUpAuto(table, running.info);
    for (const suite of test.suite.path) for (const hook of suite.hooks.beforeEach) await call(hook.body, hook.layers);
  });
  if (ready) await attemptTo(() => call(test.body));

  running.info.status = skipped ? 'skipped' : errors.length || running.softErrors.length ? 'failed' : 'passed';
  running.info.error = errors[0];
  // Clean-up gets its own time, so a test that ran out still leaves nothing behind.
  const spent = Date.now() - running.startedAt;
  if (!skipped || ready) {
    running.setTimeout(spent + project.timeout);
    running.expired = new Promise(() => {});
    for (const suite of test.suite.path.toReversed()) for (const hook of suite.hooks.afterEach) await attemptTo(() => call(hook.body, hook.layers));
  }
  const pageErrors = running.errorSources.flatMap((read) => read());
  errors.push(...(await pool.tearDown()), ...running.softErrors);
  running.finish();
  current.test = null;

  const failed = errors.length > 0;
  let status = skipped && !failed ? 'skipped' : failed ? 'failed' : 'passed';
  if (running.expected === 'failed' && status !== 'skipped') {
    status = failed ? 'passed' : 'failed';
    if (failed) errors.length = 0;
    else errors.push(new Error('Expected to fail, but passed'));
  }
  return {
    status, duration: Date.now() - running.startedAt, errors: errors.map((error) => describeError(trimStack(error), file)),
    steps: running.steps, page_errors: status === 'failed' ? pageErrors : [],
  };
}

// --- running a group ---

async function runHook(hook, project, suites) {
  const table = resolveFixtures(hook.layers, project.use, suites.flatMap((suite) => suite.uses));
  const info = { project, config: current.config, workerIndex: current.workerIndex, parallelIndex: current.parallelIndex, setTimeout() {}, annotations: [] };
  const own = current.test;
  const defaults = current.requestDefaults;
  current.requestDefaults = requestDefaults(table);
  const pool = new FixturePool('hook', workerPool);
  let errors;
  try {
    await record(hook.title, 'hook', async () => hook.body(await pool.values(parameterNames(hook.body), table, info), own?.info ?? info));
  } finally {
    errors = await pool.tearDown();
    current.requestDefaults = defaults;
  }
  if (errors.length) throw errors[0];
}

async function runGroup({ project: projectIndex, file, tests, attempt, serial }) {
  const project = (current.project = current.config.projects[projectIndex]);
  const all = [...testsIn(await loadFile(file))];
  const open = [];

  const leave = async (keep) => {
    const errors = [];
    while (open.length > keep) {
      const { suite, entered } = open.pop();
      if (!entered) continue;
      for (const hook of suite.hooks.afterAll) await runHook(hook, project, suite.path).catch((error) => errors.push(error));
    }
    return errors;
  };

  for (const [position, index] of tests.entries()) {
    const test = all[index];
    const path = test.suite.path;
    const shared = open.findIndex(({ suite }, i) => suite !== path[i]);
    await leave(shared < 0 ? Math.min(open.length, path.length) : shared);
    for (const suite of path.slice(open.length)) open.push({ suite, entered: false });

    current.connection.send({ begin: { index } });
    const result = await runTest(test, file, project, attempt, async () => {
      for (const entry of open) {
        if (entry.entered) continue;
        entry.entered = true;
        for (const hook of entry.suite.hooks.beforeAll) await runHook(hook, project, entry.suite.path);
      }
    });

    const last = position === tests.length - 1;
    // After a failure the engine carries on in a fresh worker, as leftovers could spoil the rest.
    if (last || result.status === 'failed') {
      const errors = await leave(0);
      if (errors.length) {
        result.status = 'failed';
        result.errors.push(...errors.map((error) => describeError(trimStack(error), file)));
      }
    }
    current.connection.send({ end: { index, ...result } });
    if (result.status === 'failed') {
      await workerPool.tearDown();
      workerPool = new FixturePool('worker');
      return { remaining: tests.slice(position + 1), failed: true, serial };
    }
  }
  return { remaining: [], failed: false, serial };
}

// --- the engine's side ---

const HANDLERS = {
  async collect(request) {
    current.connection.send({ collected: await collectAll(request) });
  },
  async run(group) {
    let outcome;
    try {
      outcome = await runGroup(group);
    } catch (error) {
      current.connection.send({ end: { index: group.tests[0], status: 'failed', duration: 0, errors: [describeError(error, group.file)], steps: [], page_errors: [] } });
      outcome = { remaining: group.tests.slice(1), failed: true };
    }
    current.connection.send({ done: { remaining: outcome.remaining, failed: outcome.failed } });
  },
  async global({ stage }) {
    for (const step of current.config[stage]) {
      const module = typeof step === 'function' ? { default: step } : await import(pathToFileURL(step).href);
      const run = module.default?.default ?? module.default;
      const teardown = await run(current.config);
      if (stage === 'globalSetup' && typeof teardown === 'function') current.config.globalTeardown.unshift(teardown);
    }
    current.connection.send({ global_done: { env: { ...process.env } } });
  },
  async stop() {
    await workerPool.tearDown();
    process.exit(0);
  },
  async start({ config: path, isolate, env, worker_index, parallel_index }) {
    for (const name of Object.keys(process.env)) if (!(name in env)) delete process.env[name];
    Object.assign(process.env, env, { TEST_WORKER_INDEX: String(worker_index), TEST_PARALLEL_INDEX: String(parallel_index) });
    current.workerIndex = worker_index;
    current.parallelIndex = parallel_index;
    const config = (current.config = await loadConfig(path ?? undefined, process.cwd()));
    if (isolate !== null) for (const project of config.projects) project.use.isolate = isolate;
    const { root, workers, forbidOnly, maxFailures, globalSetup, globalTeardown, webServers, projects } = config;
    current.connection.send({
      ready: {
        root, workers: workers === undefined ? null : String(workers), forbid_only: forbidOnly, max_failures: maxFailures,
        global_setup: globalSetup.length > 0, global_teardown: globalTeardown.length > 0, web_servers: webServers,
        projects: projects.map(({ name, dependencies, use }) => ({ name, dependencies, browser: use.browserName ?? use.defaultBrowserType ?? 'chromium' })),
      },
    });
  },
};

current.connection = await Connection.open(process.argv[2]);
let queue = Promise.resolve();
current.connection.onmessage = (message) => {
  const [[kind, payload]] = Object.entries(message);
  queue = queue.then(() => HANDLERS[kind](payload)).catch((error) => current.connection.send({ broken: describeError(error, process.cwd()) }));
};
