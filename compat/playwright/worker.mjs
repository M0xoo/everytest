// Runs test files. The engine decides what runs here and when.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import { createRequire, enableCompileCache } from 'node:module';
import { join, relative, sep } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { loaded, toJavaScript } from './loader.mjs';
import { loadConfig, matchesAny } from './config.mjs';
import { Connection } from './connection.mjs';
import { current, doing, now, record, told, trimStack, within } from './current.mjs';
import { KEPT_BACK, walk, wouldTake } from './files.mjs';
import { FixturePool, areShared, defaultsOf, parameterNames, resolveFixtures } from './fixtures.mjs';
import { Chance, Journal, withChance } from './journal.mjs';
import { collect, Skipped, Suite } from './registry.mjs';
import { browserOf } from './page.mjs';
import { pack } from './values.mjs';

enableCompileCache();

const files = new Map();
let workerPool = new FixturePool('worker');

// --- finding tests ---

async function loadFile(path) {
  if (!files.has(path)) {
    const root = new Suite('', null);
    const chance = current.keepAfter === null ? undefined : new Chance();
    doing(`Loading ${relative(process.cwd(), path)}`);
    await told();
    await collect(root, () => withChance(chance, () => import(pathToFileURL(path).href)));
    files.set(path, { root, chance });
  }
  return files.get(path).root;
}

/** The file as it is now, declared from scratch but with the same time and random values. */
async function loadAgain(path) {
  const { chance } = files.get(path);
  const root = new Suite('', null);
  chance.rewind();
  delete createRequire(path).cache[path];
  await collect(root, () => withChance(chance, () => import(`${pathToFileURL(path).href}?again=${now()}`)));
  return root;
}

/** Tests in the order they run; ids stay the same in every worker that loads the file. */
function* testsIn(suite) {
  for (const child of suite.children) {
    if (child instanceof Suite) yield* testsIn(child);
    else yield child;
  }
}

const titlesOf = (test) => [...test.suite.path.map((suite) => suite.title), test.title].filter(Boolean);
/** Whether given apart or written in a title, from the outside in. */
const tagsOf = (test) => [...test.suite.path, test].flatMap(({ title, tags }) => [...(title.match(/@\S+/g) ?? []), ...tags]);
/** What `Mask::read_env` in crates/protocol/src/mask.rs hides, for the names of folders. */
const NAMES_A_SECRET = /(?:^|_)(?:PASSWORD|PASSWD|PASSPHRASE|SECRET|TOKEN)$|(?:API_KEY|ACCESS_KEY|PRIVATE_KEY)$/i;
const withoutSecrets = (title) => Object.entries(process.env)
  .filter(([name, value]) => NAMES_A_SECRET.test(name) && value.length >= 8)
  .reduce((shown, [, value]) => shown.replaceAll(value, ' '), title);
const inherited = (test, key) => test.suite.path.findLast((suite) => suite[key] !== undefined)?.[key];
const isOnly = (test) => test.only || test.suite.path.some((suite) => suite.only);

/** What a test has to stay together with. */
function companyOf(test, project, index) {
  const { path } = test.suite;
  const mode = (suite) => suite.mode ?? (suite === path[0] && project.fullyParallel ? 'parallel' : undefined);
  const name = (fits) => {
    const depth = path.findIndex((suite) => mode(suite) && fits(mode(suite)));
    return depth < 0 ? undefined : `${depth}:${path.slice(0, depth + 1).map(({ title }) => title).join('>')}`;
  };
  const serial = name((mode) => mode === 'serial');
  if (!path.some((suite) => mode(suite) === 'parallel')) return { key: 'file', serial };
  const sequential = name((mode) => mode !== 'parallel');
  if (sequential) return { key: `suite:${sequential}`, serial };
  if (path.some(({ hooks }) => hooks.beforeAll.length || hooks.afterAll.length)) return { key: 'hooks', divisible: true };
  return { key: `test:${index}` };
}

/** Whether a filter, a part of a path or a regular expression for one, is about a file. */
function selects({ file }, path) {
  // Windows knows two ways to write a path.
  return [path, path.replaceAll(sep, '/')].some((spelled) => {
    if (spelled.includes(file)) return true;
    try {
      return new RegExp(file, 'i').test(spelled);
    } catch {
      return false;
    }
  });
}

const writes = [process.stdout, process.stderr].map((stream) => stream.write.bind(stream));

/** What is printed reaches the engine another way than our messages. This says in it where the test `id` begins, or that one is over. */
function mark(id = '') {
  for (const write of writes) write(`\0${id}\0\n`);
}

const hash = (text) => createHash('sha1').update(text).digest('hex').slice(0, 20);

/** Text with a dash for whatever is awkward in a path. */
const forPath = (text) => text.replace(/[\x00-\x2c\x2e\x2f\x3a-\x40\x5b-\x60\x7b-\x7f]+/g, '-');

/** The folder for what a test makes, as Playwright and `run.rs` in crates/engine/src/native name it. */
function folderOf(file, title) {
  const LONGEST = 60;
  let shown = withoutSecrets(title);
  // Without what is hidden, it could be the title of another test.
  if (shown !== title) shown += ` ${hash(title).slice(0, 5)}`;
  const name = `${file.replace(/(\.(spec|test))\.[^.]+$/, '').replaceAll(sep, '-')}-${forPath(shown)}`;
  const characters = [...name];
  if (characters.length <= LONGEST) return name;
  const middle = `-${hash(name).slice(0, 5)}-`;
  const left = LONGEST - middle.length;
  const start = Math.floor(left / 2);
  return characters.slice(0, start).join('') + middle + characters.slice(start - left).join('');
}

/** What Playwright calls a test: the same for as long as its file, its titles and its project are. */
function idOf(project, path, titles, round) {
  const file = relative(project.testDir, path).replaceAll('\\', '/');
  return `${hash(file)}-${hash(`[project=${project.name}]${[file, ...titles].join('\x1e')}${round ? ` (repeat:${round})` : ''}`)}`;
}

function optionPattern(option, text) {
  if (!text) return undefined;
  try {
    const [, source, flags] = text.match(/^\/(.*)\/([gi]*)$/) ?? [, text, 'gi'];
    return new RegExp(source, flags);
  } catch (error) {
    throw new Error(`${option} "${text}" is not a regular expression: ${error.message.split(': ').at(-1)}`);
  }
}

async function collectAll({ projects, filters, ...given }) {
  const { config } = current;
  const grep = optionPattern('--grep', given.grep);
  const grepInvert = optionPattern('--grep-invert', given.grepInvert);
  const { onlyListed, notListed } = given;
  const isListed = (path) => !onlyListed || onlyListed.some(({ file }) => file === relative(config.testDir, path).replaceAll('\\', '/'));
  const tests = [];
  const errors = [];
  const declared = {};
  for (const [projectIndex, project] of config.projects.entries()) {
    if (!projects.includes(projectIndex)) continue;
    // Those that Git ignores were not sent to where this runs.
    for (const path of given.keptBack) {
      const isWanted = wouldTake(project.testDir, project.respectGitIgnore, path) && matchesAny(project.testMatch, path)
        && !matchesAny(project.testIgnore, path) && (!filters.length || filters.some((filter) => selects(filter, path)))
        && isListed(path);
      if (isWanted && !existsSync(path) && !errors.some((error) => error.file === path)) errors.push({ file: path, message: KEPT_BACK });
    }
    for (const path of [...walk(project.testDir, project.respectGitIgnore)].filter((path) => /\.[cm]?[jt]sx?$/.test(path)).sort()) {
      const local = relative(config.root, path);
      if (!matchesAny(project.testMatch, path) || matchesAny(project.testIgnore, path)) continue;
      if (filters.length && !filters.some((filter) => selects(filter, path))) continue;
      const fromTests = relative(config.testDir, path).replaceAll('\\', '/');
      if (!isListed(path)) continue;
      let suite;
      try {
        suite = await loadFile(path);
      } catch (error) {
        errors.push({ file: path, ...describeError(error, path) });
        continue;
      }
      const all = [...testsIn(suite)];
      const count = all.length;
      declared[path] = count;
      for (const [index, test] of all.entries()) {
        const titles = titlesOf(test);
        const tags = tagsOf(test).filter((tag) => !titles.join(' ').includes(tag));
        const full = [project.name, local, ...titles, ...tags].join(' ');
        if (filters.length && !filters.some((filter) => selects(filter, path) && (!filter.line || filter.line === test.line))) continue;
        if (project.grep.length && !matchesAny(project.grep, full)) continue;
        if (project.grepInvert.length && matchesAny(project.grepInvert, full)) continue;
        if (grep && !matchesAny([grep], full)) continue;
        if (grepInvert && matchesAny([grepInvert], full)) continue;
        const isIn = (listed) =>
          (listed.project ?? project.name) === project.name && listed.file === fromTests && listed.titles.every((title, at) => title === titles[at]);
        if (onlyListed && !onlyListed.some(isIn)) continue;
        if (notListed.some(isIn)) continue;
        const { key, serial, divisible = false } = companyOf(test, project, index);
        for (let round = 0; round < project.repeatEach; round++) {
          tests.push({
            id: idOf(project, path, titles, round), project: projectIndex, file: path, index: round * count + index, titles, tags, all_tags: tagsOf(test), line: test.line, column: test.column, only: isOnly(test), round,
            annotations: [...test.suite.path.flatMap((suite) => suite.annotations), ...test.annotations],
            suites: test.suite.path.slice(1).map(({ title, line, column }) => ({ title, line, column })),
            timeout: inherited(test, 'timeout') ?? project.timeout,
            plugins: [{ plugin: browserOf(project.use) }],
            group: `${projectIndex}:${path}:${key}:${round}`, is_divisible: divisible, serial: serial && `${serial}:${round}`, retries: inherited(test, 'retries') ?? project.retries,
          });
        }
      }
    }
  }
  const chosen = tests.some((test) => test.only) ? tests.filter((test) => test.only) : tests;
  return { tests: chosen, errors, has_only: chosen !== tests, declared };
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
  startedAt = now();
  expected = 'passed';
  #timer;
  #expire;
  #slot = null;
  #apart = 0;
  #began = this.startedAt;
  #isCleaningUp = false;
  #isFinished = false;

  constructor(test, project, file, attempt, round) {
    this.test = test;
    this.limit = inherited(test, 'timeout') ?? project.timeout;
    this.#expect();
    this.setTimeout(this.limit);
    const running = this;
    const folder = folderOf(relative(project.testDir, file), titlesOf(test).join(' '))
      + [project.name && `-${forPath(project.name)}`, attempt && `-retry${attempt}`, round && `-repeat${round}`].filter(Boolean).join('');
    this.info = {
      title: test.title, titlePath: [relative(project.testDir, file), ...titlesOf(test)], tags: tagsOf(test), file, line: test.line, column: test.column,
      retry: attempt, repeatEachIndex: round, project, config: current.config, workerIndex: current.workerIndex, parallelIndex: current.parallelIndex,
      annotations: this.annotations, attachments: [], errors: this.softErrors, outputDir: join(project.outputDir, folder), snapshotSuffix: '',
      outputPath: (...parts) => {
        mkdirSync(this.info.outputDir, { recursive: true });
        return join(this.info.outputDir, ...parts);
      },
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

  #expect() {
    this.expired = new Promise((_, reject) => (this.#expire = reject));
    this.expired.catch(() => {});
  }

  #annotateIf(type, [condition = true, description]) {
    if (condition) this.annotate(type, description);
  }

  annotate(type, description) {
    this.annotations.push({ type, description });
    this.obey(type, description);
  }

  obey(type, description) {
    const expected = { skip: 'skipped', fixme: 'skipped', fail: 'failed' }[type];
    if (expected) this.info.expectedStatus = expected;
    if (expected === 'skipped') throw new Skipped(description ?? '');
    if (type === 'fail') this.expected = 'failed';
    if (type === 'slow') this.setTimeout(this.limit * 3);
  }

  /** Counts a new limit from the beginning of the test, or of the fixture that has time of its own. */
  setTimeout(limit) {
    if (this.#slot) this.#slot.limit = limit;
    else this.limit = limit;
    this.#wind();
  }

  /** Gives the fixture `name` `limit` of its own, which is not the test's time. Zero is no limit. */
  async apart(name, limit, work) {
    const before = this.#slot;
    const began = now();
    this.#slot = { name, began, limit };
    this.#wind();
    try {
      return await work();
    } finally {
      if (before) before.began += now() - began;
      else this.#apart += now() - began;
      this.#slot = before;
      this.#wind();
    }
  }

  /** Gives what cleans up its own time, whatever came before. */
  allowCleanUp(time) {
    this.#slot = null;
    this.#apart = 0;
    this.#began = now();
    this.#isCleaningUp = true;
    this.#expect();
    this.setTimeout(time);
  }

  #exceeded() {
    const { name, limit } = this.#slot ?? {};
    if (name) return `Fixture "${name}" timeout of ${limit}ms exceeded during setup`;
    return `Test timeout of ${this.limit}ms exceeded${this.#isCleaningUp ? ' while cleaning up' : ''}`;
  }

  #wind() {
    const { began, limit: given } = this.#slot ?? { began: this.#began + this.#apart, limit: this.limit };
    const limit = current.debug ? 0 : given;
    this.deadline = limit ? began + limit : Infinity;
    clearTimeout(this.#timer);
    if (this.#isFinished) return;
    this.tell();
    if (!limit) return;
    // Calls into the engine give up at the deadline and say why, so let them speak too.
    this.#timer = setTimeout(() => {
      this.checkTime();
      this.#timer = setTimeout(() => {
        // The first look came too early if the timer was ahead of the clock.
        this.checkTime();
        this.#expire(this.outOfTime);
      }, 100);
    }, Math.max(0, this.deadline - now()));
  }

  /** Tells the engine which limit holds. */
  tell() {
    doing(this.deadline === Infinity ? '' : this.#exceeded(), this.deadline - now());
  }

  /** Notices that the time ended while the test was waiting. One that is late without having waited is not out of time, as in Playwright. */
  checkTime() {
    if (now() < this.deadline) return;
    this.outOfTime ??= new Error(`${this.#exceeded()}.`);
  }

  /** Stops waiting for the test. */
  giveUp(error) {
    this.#expire(error);
  }

  finish() {
    this.#isFinished = true;
    clearTimeout(this.#timer);
  }
}

const isOutOfTime = (error) => /^(Test|Fixture ".*") timeout of /.test(error?.message);

class TestRun {
  #chance = new Chance();

  constructor(test, file, project, attempt, round) {
    Object.assign(this, { file, project, attempt, round, suites: test.suite.path, layers: test.layers });
    this.table = this.#tableFor(test.layers);
    this.pool = new FixturePool('test', workerPool);
    this.#begin(test);
  }

  #begin(test) {
    this.test = test;
    this.errors = [];
    this.page = null;
    this.skipped = false;
    const pageErrors = this.running?.errorSources ?? [];
    for (const read of pageErrors) read().length = 0;
    this.running = current.test = new RunningTest(test, this.project, this.file, this.attempt, this.round);
    this.running.errorSources = pageErrors;
    Object.assign(current, defaultsOf(this.table));
  }

  #tableFor(layers) {
    return resolveFixtures(layers, this.project.use, this.suites.flatMap((suite) => suite.uses));
  }

  async #attempt(run) {
    const problems = [];
    await told();
    try {
      await Promise.race([run(), this.running.expired]);
    } catch (error) {
      problems.push(error);
    }
    const { outOfTime, softErrors } = this.running;
    this.running.outOfTime = undefined;
    // After what went wrong before, as the first error says how the test ended.
    if (outOfTime) (softErrors.length ? softErrors : this.errors).push(outOfTime);
    if (problems[0] instanceof Skipped) this.skipped = true;
    else this.errors.push(...problems.filter((problem) => !outOfTime || problem !== outOfTime));
    return !problems.length && !outOfTime;
  }

  async #call(hook, layers = this.layers) {
    const visible = layers === this.layers ? this.table : this.#tableFor(layers);
    return hook(await this.pool.values(parameterNames(hook), visible, this.running.info), this.running.info);
  }

  #annotate(test) {
    const given = [...this.suites.flatMap((suite) => suite.annotations), ...test.annotations];
    this.running.annotations.push(...given);
    for (const { type, description } of given) this.running.obey(type, description);
  }

  /** Whether the answer to a condition is the same for all tests of its suite. */
  isShared({ condition, layers }) {
    return areShared(this.#tableFor(layers), parameterNames(condition));
  }

  /** Marks the test if the condition holds, and answers whether it does. */
  async applies({ type, condition, description, layers }) {
    const holds = Boolean(await this.#call(condition, layers));
    if (holds) this.running.annotate(type, description);
    return holds;
  }

  async setUp(beforeAll) {
    this.ready = await this.#attempt(async () => {
      this.#annotate(this.test);
      await beforeAll();
      await this.pool.setUpAuto(this.table, this.running.info);
      for (const suite of this.suites) {
        for (const condition of suite.conditions) if (!this.isShared(condition)) await this.applies(condition);
        for (const hook of suite.hooks.beforeEach) await this.#call(hook.body, hook.layers);
      }
    });
    this.bodyStart = now() - this.running.startedAt;
  }

  /** Runs the test's own function. */
  async runBody(journal) {
    const { body } = this.test;
    const { info } = this.running;
    this.journal = journal;
    this.settled = false;
    await this.#attempt(async () => {
      // Fixtures stay as they are when the test runs again, so what they do is not part of the journal.
      const values = await this.pool.values(parameterNames(body), this.table, info);
      current.journal = journal;
      try {
        await withChance(journal && this.#chance, () => body(values, info));
      } finally {
        this.settled = true;
      }
    });
    current.journal = null;
  }

  /** Looks at the page while it still shows what went wrong. */
  async examine() {
    const failed = this.errors.length || this.running.softErrors.length;
    if (!failed || this.skipped || !this.running.lastCall) return;
    doing('Looking at the page');
    const { page, target } = this.running.lastCall;
    this.page = await Promise.race([page._look(target), sleep(2000, null, { ref: false })]).catch(() => null);
    const unloaded = this.page?.unloaded;
    if (unloaded) unloaded.asked = now() - this.running.startedAt - unloaded.asked;
  }

  /** Milliseconds a new attempt would not have to spend again, or nothing when this one cannot be carried on. */
  saving(testChanged) {
    const resume = this.journal?.resumeAt(testChanged);
    return resume && (resume.keep ? this.journal.entries[resume.keep - 1].end : this.bodyStart);
  }

  /** Whether the test stopped in a way, and late enough, that carrying on from there is worth something. */
  get isWorthKeeping() {
    const failed = this.ready && this.errors.length && this.settled && !this.skipped && this.running.expected === 'passed';
    return Boolean(failed && this.journal && this.saving(true) >= current.keepAfter);
  }

  /** Runs `test` in place of the one that stopped, from where it stopped. Answers why that did not work, if so. */
  async carryOn(test, testChanged, saved) {
    const before = this.journal;
    const resume = before.resumeAt(testChanged);
    if (!resume) return 'the test uses more than one page, and only one can be loaded again';
    const kept = before.entries.slice(0, resume.keep);
    if (kept.some((entry) => entry.end === undefined)) return 'a step it did not wait for is still running';
    // Going on for longer than it takes to get here again would be slower than starting over.
    const target = before.stoppedAt;
    const patience = (before.entries[target]?.start ?? before.entries.at(-1)?.end ?? this.bodyStart) + 500;
    const addresses = before.entries.filter(({ page }) => page).map(({ page }) => [page, page.url()]);

    this.#begin(test);
    this.#annotate(test);
    let timer;
    const journal = new Journal({
      kept,
      loadedAt: before.loadedAt,
      saved,
      stored: before.stored,
      goLive: async () => {
        this.#chance.forgetRest();
        for (const [page, url] of addresses) page.restore(url);
        timer = setTimeout(() => this.running.giveUp(new Error('it got no further')), patience);
        await resume.page?.reload(resume.stored);
      },
    });
    journal.target = target;
    journal.onSuccess = (position) => {
      if (position < target) return;
      journal.ahead = true;
      clearTimeout(timer);
    };
    this.#chance.rewind();
    await this.runBody(journal);
    clearTimeout(timer);
    if (journal.ahead) await this.examine();
    if (journal.diverged || journal.isReplaying) return 'the test changed before the step it stopped at';
    if (this.errors.length && !journal.ahead) return journal.entries.length > target ? 'it stopped at the same step again' : 'an earlier step failed when it was done again';
    return undefined;
  }

  /** The outcome as it is, with nothing cleaned up. */
  get result() {
    const failed = this.errors.length + this.running.softErrors.length > 0;
    return this.#describe([...this.errors, ...this.running.softErrors], failed ? 'failed' : 'passed');
  }

  #describe(errors, status) {
    return {
      status, expected: this.running.expected, duration: now() - this.running.startedAt, errors: errors.map((error) => describeError(trimStack(error), this.file)),
      steps: this.running.steps, annotations: this.running.annotations, page: status === 'failed' ? this.page : null, page_errors: status === 'failed' ? this.running.errorSources.flatMap((read) => read()) : [],
    };
  }

  /** Runs what follows the test and answers how everything went. */
  async finish() {
    const { running, errors } = this;
    current.test = running;
    running.info.status = this.skipped ? 'skipped' : errors.length || running.softErrors.length ? 'failed' : 'passed';
    running.info.error = errors[0];
    // Clean-up gets its own time, so a test that ran out still leaves nothing behind.
    const time = running.limit && this.project.timeout && Math.max(running.limit, this.project.timeout);
    if (!this.skipped || this.ready) {
      for (const suite of this.suites.toReversed()) for (const hook of suite.hooks.afterEach) {
        running.allowCleanUp(time);
        await this.#attempt(() => this.#call(hook.body, hook.layers));
      }
    }
    running.allowCleanUp(time);
    const pageErrors = running.errorSources.flatMap((read) => read());
    errors.push(...(await this.pool.tearDown()), ...running.softErrors);
    this.pause();

    const failed = errors.length > 0;
    let status = this.skipped && !failed ? 'skipped' : failed ? 'failed' : 'passed';
    if (running.expected === 'failed' && status !== 'skipped') {
      status = failed && !isOutOfTime(errors[0]) ? 'passed' : 'failed';
      if (!failed) errors.push(new Error('Expected to fail, but passed'));
    }
    return { ...this.#describe(errors, status), page_errors: status === 'failed' ? pageErrors : [] };
  }

  pause() {
    this.running.finish();
    current.test = null;
    current.lastInfo = this.running.info;
  }
}

// --- running a group ---

/** Between tests nothing else would end the hook, or hear of what fails where nothing waits. */
async function alone(work, title, limit) {
  const failed = new Promise((_, reject) => (current.giveUpHook = reject));
  try {
    await within(limit, (time) => `"${title.replace(/ hook$/, '')}" hook timeout of ${time}ms exceeded`, () => Promise.race([work(), failed]));
  } finally {
    current.giveUpHook = null;
  }
}

async function runHook(hook, project, suites) {
  const table = resolveFixtures(hook.layers, project.use, suites.flatMap((suite) => suite.uses));
  const info = { project, config: current.config, workerIndex: current.workerIndex, parallelIndex: current.parallelIndex, setTimeout: (time) => current.limit?.(time), annotations: [] };
  const own = current.test;
  const given = own?.info ?? current.lastInfo ?? info;
  const { requestDefaults, contextDefaults } = current;
  Object.assign(current, defaultsOf(table));
  const pool = new FixturePool('hook', workerPool);
  let errors;
  try {
    current.hookInfo = given;
    const work = () => record(hook.title, 'hook', async () => hook.body(await pool.values(parameterNames(hook.body), table, info), given));
    await (own ? work() : alone(work, hook.title, project.timeout));
  } finally {
    errors = await pool.tearDown();
    own?.tell();
    current.hookInfo = null;
    Object.assign(current, { requestDefaults, contextDefaults });
  }
  if (errors.length) throw errors[0];
}

async function runGroup({ project: projectIndex, file, tests, keep }) {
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

  for (const [position, { index, attempt }] of tests.entries()) {
    const test = all[index % all.length];
    const { path } = test.suite;
    for (const suite of path.slice(open.length)) open.push({ suite, entered: false, marks: [] });

    mark(idOf(project, file, titlesOf(test), Math.floor(index / all.length)));
    current.connection.send({ begin: { index } });
    const run = new TestRun(test, file, project, attempt, Math.floor(index / all.length));
    await run.setUp(async () => {
      for (const { type, description } of open.flatMap(({ marks }) => marks)) run.running.annotate(type, description);
      for (const entry of open) {
        if (entry.entered) continue;
        entry.entered = true;
        for (const condition of entry.suite.conditions.filter((condition) => run.isShared(condition))) {
          entry.marks.push(condition);
          if (!(await run.applies(condition))) entry.marks.pop();
        }
        for (const hook of entry.suite.hooks.beforeAll) await runHook(hook, project, entry.suite.path);
      }
    });
    if (run.ready) await run.runBody(keep ? new Journal() : null);
    await run.examine();
    if (run.isWorthKeeping) {
      stopped = { run, index, leave: () => leave(0) };
      mark();
      current.connection.send({ end: { index, kept: true, ...run.result } });
      run.pause();
      return { remaining: [], failed: true, kept: true };
    }
    const result = await run.finish();

    // After a failure the engine carries on in a fresh worker, as leftovers could spoil the rest.
    const next = result.status === 'failed' ? undefined : tests[position + 1];
    const ahead = next ? all[next.index % all.length].suite.path : [];
    const shared = open.findIndex(({ suite }, i) => suite !== ahead[i]);
    const errors = await leave(shared < 0 ? open.length : shared);
    if (errors.length) {
      errors.push(...(await leave(0)));
      result.status = 'failed';
      result.errors.push(...errors.map((error) => describeError(trimStack(error), file)));
    }
    mark();
    current.connection.send({ end: { index, ...result } });
    if (result.status === 'failed') {
      await workerPool.tearDown();
      workerPool = new FixturePool('worker');
      return { remaining: tests.slice(position + 1), failed: true };
    }
  }
  return { remaining: [], failed: false };
}

// --- carrying on ---

/** The test that stopped and was kept, with everything around it still set up. */
let stopped = null;

const IMPORTS = /^import\s[^;]*?from\s*['"][^'"]+['"]/gm;

/** A test file without the body of one test. Which imports are left in its JavaScript depends on that body too, so they count as written. */
function around(path, body) {
  const source = loaded.get(path);
  return [...(source.match(IMPORTS) ?? []), toJavaScript(path, source).replace(IMPORTS, '').replace(String(body), '')].join('\n');
}

/** The test to carry on with, and whether it is another one than before; or why there is none. */
async function findChanges({ run, index }) {
  const changed = [...loaded].filter(([path, source]) => !existsSync(path) || readFileSync(path, 'utf8') !== source).map(([path]) => path);
  const other = changed.find((path) => path !== run.file);
  if (other) return { problem: `${relative(process.cwd(), other)} changed` };
  if (!changed.length) return { test: run.test, testChanged: false };

  const before = around(run.file, run.test.body);
  const root = await loadAgain(run.file);
  const all = [...testsIn(root)];
  const test = all[index % all.length];
  // Hooks, fixtures and helpers have already run as they were.
  if (!test || before !== around(run.file, test.body)) return { problem: `${relative(process.cwd(), run.file)} changed outside of this test` };
  return { test, testChanged: true };
}

async function carryOn() {
  const { run, index } = stopped;
  const { problem, test, testChanged } = await findChanges(stopped).catch((error) => ({ problem: `the test file no longer loads: ${error.message}` }));
  if (problem) return { problem };
  const saved = run.saving(testChanged);
  if (saved < current.keepAfter) return { problem: 'that is as quick as carrying on' };
  const { stoppedAt } = run.journal;
  const repeated = testChanged ? null : Math.max(0, stoppedAt - (run.journal.resumeAt(false)?.keep ?? stoppedAt));
  const failure = await run.carryOn(test, testChanged, saved);
  if (failure) return { problem: failure, repeated, stuck: failure === 'it stopped at the same step again' && run.journal.isStuck };
  const { result } = run;
  // One that is still busy, or stopped somewhere odd, cannot be carried on a second time.
  const kept = run.isWorthKeeping;
  run.pause();
  return { result: { index, kept, ...result }, repeated };
}

// --- the engine's side ---

/** The config as reports show it. */
function describe({ testDir, projects, forbidOnly, failOnFlakyTests, globalTimeout, maxFailures, shard, quiet, workers, source }) {
  const known = projects.map(({ name, testDir, outputDir, repeatEach, retries, metadata, testIgnore, testMatch, timeout }) => ({
    id: name, name, testDir, outputDir, repeatEach, retries, metadata, testIgnore: testIgnore.map(String), testMatch: testMatch.map(String), timeout,
  }));
  return {
    rootDir: testDir, failOnFlakyTests, forbidOnly, fullyParallel: source.fullyParallel ?? false, globalTimeout, maxFailures,
    metadata: source.metadata ?? {}, projects: known, quiet, shard, workers,
  };
}

const HANDLERS = {
  async collect(request) {
    current.connection.send({ collected: await collectAll(request) });
  },
  async run(group) {
    let outcome;
    try {
      outcome = await runGroup(group);
    } catch (error) {
      mark();
      current.connection.send({ end: { index: group.tests[0].index, status: 'failed', duration: 0, errors: [describeError(error, group.file)], steps: [], page_errors: [] } });
      outcome = { remaining: group.tests.slice(1), failed: true };
    }
    current.connection.send({ done: { remaining: outcome.remaining, failed: outcome.failed, kept: outcome.kept ?? false } });
  },
  async carry_on() {
    const outcome = await carryOn();
    mark();
    current.connection.send({ carried_on: { problem: null, result: null, stuck: false, repeated: null, ...outcome } });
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
    if (stopped) {
      await stopped.run.finish();
      await stopped.leave();
    }
    const problems = await workerPool.tearDown();
    // Now, as the engine may end the process once the connection is closed.
    for (const listener of process.rawListeners('exit')) {
      process.off('exit', listener);
      try {
        listener.call(process, 0);
      } catch (error) {
        problems.push(error);
      }
    }
    for (const problem of problems) current.connection.send({ not_cleaned_up: { why: problem?.message ?? String(problem) } });
    await current.connection.end();
    process.exit(0);
  },
  async start({ config: path, overrides, keep_after, debug, env, worker_index, parallel_index }) {
    current.keepAfter = keep_after;
    current.debug = debug;
    for (const name of Object.keys(process.env)) if (!(name in env)) delete process.env[name];
    Object.assign(process.env, env, { TEST_WORKER_INDEX: String(worker_index), TEST_PARALLEL_INDEX: String(parallel_index) });
    current.workerIndex = worker_index;
    current.parallelIndex = parallel_index;
    const config = (current.config = await loadConfig(path ?? undefined, process.cwd(), overrides));
    const { root, workers, forbidOnly, maxFailures, shard, globalTimeout, failOnFlakyTests, quiet, globalSetup, globalTeardown, webServers, projects } = config;
    current.connection.send({
      ready: {
        root, workers: workers === undefined ? null : String(workers), forbid_only: forbidOnly, max_failures: maxFailures,
        shard, global_timeout: globalTimeout, fail_on_flaky_tests: failOnFlakyTests, quiet,
        test_root: config.testDir, reporter: typeof config.reporter === 'function' ? null : config.reporter, described: describe(config),
        plugins: config.source.plugins ?? {}, secrets: config.source.secrets ?? null, studio: config.source.studio ?? null, formats: config.source.formats ?? null,
        global_setup: globalSetup.length > 0, global_teardown: globalTeardown.length > 0, web_servers: webServers,
        projects: projects.map(({ name, dependencies, teardown, use, workers }) => ({
          name, dependencies, teardown, browser: browserOf(use), workers: workers === undefined ? null : String(workers),
        })),
        settled: pack(config.source),
      },
    });
  },
};

// Thrown where nothing waits for it, such as in a timer or a listener: the running test is to blame.
process.on('uncaughtException', (error) => {
  if (current.test) return current.test.giveUp(error);
  if (current.giveUpHook) return current.giveUpHook(error);
  console.error(error);
  process.exit(1);
});

current.connection = await Connection.open(process.argv[2]);
let queue = Promise.resolve();
current.connection.onmessage = (message) => {
  const [[kind, payload]] = Object.entries(message);
  queue = queue.then(() => HANDLERS[kind](payload)).catch((error) => current.connection.send({ broken: describeError(error, process.cwd()) }));
};
