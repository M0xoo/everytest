// `describe`, `it` and the hooks, in the order in which Mocha runs them.

const HOOKS = { before: 'before all', beforeEach: 'before each', afterEach: 'after each', after: 'after all' };

/** Thrown by `this.skip()`. */
class Skipped extends Error {}

class Runnable {
  constructor(title, fn, suite, type) {
    Object.assign(this, { title, fn, body: fn?.toString() ?? '', parent: suite, type, async: fn?.length ?? 0, sync: !fn?.length, pending: false });
    this.written = new Error();
  }
  get ctx() {
    return this.parent.ctx;
  }
  titlePath() {
    return [...this.parent.titlePath(), this.title];
  }
  fullTitle() {
    return this.titlePath().join(' ');
  }
  isPending() {
    return this.pending || Boolean(this.parent?.isPending());
  }
  timeout(ms) {
    if (ms === undefined) return this.limit ?? setting('defaultCommandTimeout');
    this.limit = ms;
    this.isLimited = true;
    state.relimit?.();
    return this;
  }
  slow() {
    return this;
  }
  retries(count) {
    if (count === undefined) return this.ownRetries ?? -1;
    this.ownRetries = count;
    return this;
  }
  currentRetry() {
    return this.attempt ?? 0;
  }
  isFailed() {
    return this.state === 'failed';
  }
  isPassed() {
    return this.state === 'passed';
  }
}

class Context {
  timeout(ms) {
    const { runnable } = state;
    if (ms === undefined) return runnable?.timeout();
    runnable?.timeout(ms);
    return this;
  }
  slow() {
    return this;
  }
  skip() {
    throw new Skipped('sync skip');
  }
  retries(count) {
    if (count === undefined) return state.test?.retries();
    state.test?.retries(count);
    return this;
  }
  get _runnable() {
    return state.runnable;
  }
}

class Suite {
  constructor(title, parent) {
    Object.assign(this, { title, parent, suites: [], tests: [], hooks: { before: [], beforeEach: [], afterEach: [], after: [] }, settings: {}, pending: false });
    this.root = !parent;
    this.written = new Error();
    this.ctx = parent ? Object.create(parent.ctx) : new Context();
  }
  titlePath() {
    return this.parent ? [...this.parent.titlePath(), this.title] : [];
  }
  fullTitle() {
    return this.titlePath().join(' ');
  }
  isPending() {
    return this.pending || Boolean(this.parent?.isPending());
  }
  timeout(ms) {
    if (ms === undefined) return this.limit;
    this.limit = ms;
    return this;
  }
  slow() {
    return this;
  }
  retries(count) {
    if (count === undefined) return this.settings.retries;
    this.settings.retries = count;
    return this;
  }
  /** What a hook or test of this suite is told to do differently, the nearest first. */
  *settingsAbove() {
    if (this.parent) yield* this.parent.settingsAbove();
    yield this.settings;
  }
  *allTests() {
    yield* this.tests;
    for (const suite of this.suites) yield* suite.allTests();
  }
  eachTest(callback) {
    for (const test of this.allTests()) callback(test);
  }
  total() {
    return [...this.allTests()].length;
  }
}

const root = new Suite('', null);
let current = root;
let hasOnly = false;

const split = (settings, fn) => (typeof settings === 'function' || settings === undefined ? [{}, settings ?? fn] : [settings, fn]);

const suiteWith = (marks) => (title, given, callback) => {
  const [settings, fn] = split(given, callback);
  if (typeof title !== 'string' && typeof title !== 'function') title = String(title);
  const suite = new Suite(typeof title === 'function' ? title.name : title, current);
  suite.settings = settings;
  if (fn === undefined && !marks.pending) throw new Error(`Suite "${suite.fullTitle()}" was defined but no callback was supplied. Supply a callback or explicitly skip the suite.`);
  Object.assign(suite, marks);
  hasOnly ||= Boolean(marks.only);
  current.suites.push(suite);
  current = suite;
  try {
    const result = fn?.call(suite, suite);
    if (isPromise(result)) console.warn('Returning a Promise from "describe" is not supported. Tests must be defined synchronously.');
  } finally {
    current = suite.parent;
  }
  return suite;
};

const testWith = (marks) => (title, given, callback) => {
  const [settings, fn] = split(given, callback);
  const test = new Runnable(typeof title === 'function' ? title.name : String(title), fn, current, 'test');
  Object.assign(test, { settings, cfg: settings, ...marks });
  if (fn && settings?.testIsolation !== undefined) test.fn = () => {
    // No test behind this one runs.
    root.isStopped = true;
    stop('The config passed to your test-level overrides has the following validation error:\n\nCypressError: The `testIsolation` configuration can only be overridden from a suite-level override.\n\nhttps://on.cypress.io/config');
  };
  test.pending ||= !fn;
  hasOnly ||= Boolean(marks.only);
  current.tests.push(test);
  return test;
};

const describe = Object.assign(suiteWith({}), { only: suiteWith({ only: true }), skip: suiteWith({ pending: true }) });
const it = Object.assign(testWith({}), { only: testWith({ only: true }), skip: testWith({ pending: true }), retries() {} });
const hookWith = (kind) => (name, given) => {
  const fn = typeof name === 'function' ? name : given;
  if (typeof fn !== 'function') throw new TypeError(`The hook "${kind}" needs a function`);
  const called = typeof name === 'string' ? name : fn.name;
  const hook = new Runnable(`"${HOOKS[kind]}" hook${called ? `: ${called}` : ''}`, fn, current, 'hook');
  hook.hookName = HOOKS[kind];
  // The hooks of a suite that is skipped never run.
  if (!current.isPending()) current.hooks[kind].push(hook);
  return hook;
};

Object.assign(window, {
  describe, context: describe, suite: describe, xdescribe: describe.skip, xcontext: describe.skip,
  it, specify: it, test: it, xit: it.skip, xspecify: it.skip,
  before: hookWith('before'), beforeEach: hookWith('beforeEach'), afterEach: hookWith('afterEach'), after: hookWith('after'),
  suiteSetup: hookWith('before'), suiteTeardown: hookWith('after'), setup: hookWith('beforeEach'), teardown: hookWith('afterEach'),
});

window.Mocha = Object.assign(function Mocha() {}, { Runnable, Test: Runnable, Hook: Runnable, Suite, Context, reporters: {} });
window.mocha = { suite: root, options: {} };

// --- which tests ---

/** Leaves only what `only` marks, as Mocha does. */
const isChosen = (suite) => {
  const tests = suite.tests.filter(({ only }) => only);
  const suites = suite.suites.filter((inner) => inner.only || isMarkedInside(inner));
  if (tests.length || suites.length) {
    suite.tests = tests;
    suite.suites = suites;
    for (const inner of suites) if (isMarkedInside(inner)) isChosen(inner);
  }
};
const isMarkedInside = (suite) => suite.tests.some(({ only }) => only) || suite.suites.some((inner) => inner.only || isMarkedInside(inner));

/** Every test in the order in which it runs. */
const numbered = () => {
  if (hasOnly) isChosen(root);
  const all = [...root.allTests()];
  all.forEach((test, index) => (test.index = index));
  // Cypress counts the suites too.
  let count = 0;
  const number = (suite) => {
    count++;
    for (const test of suite.tests) test.number = ++count;
    suite.suites.forEach(number);
  };
  number(root);
  return all;
};

const settingsOf = (runnable) => {
  const own = runnable.settings ? [runnable.settings] : [];
  return Object.assign({}, ...runnable.parent.settingsAbove(), ...own);
};

const retriesOf = (test) => {
  if (test.ownRetries !== undefined) return test.ownRetries;
  const { retries = config.values.retries } = settingsOf(test);
  const count = isDefined(retries) && typeof retries === 'object' ? retries.runMode : retries;
  return typeof count === 'number' ? count : 0;
};

/** Whether the test is for this browser. */
const isForHere = (test) => {
  const { browser } = settingsOf(test);
  return browser === undefined || Cypress.isBrowser(browser);
};

// --- running them ---

/** A failure that the test's own listeners do not want to see is none. */
const heard = (error, runnable) => {
  if (!isHeard('fail')) return error;
  try {
    // Commands in a listener make no sense.
    tell('fail', error, runnable);
    return null;
  } catch (other) {
    return toError(other);
  }
};

const NEVER_DONE = (ms) => `Timed out after \`${ms}ms\`. The \`done()\` callback was never invoked!`;
const NEVER_RESOLVED = (ms) => `Timed out after \`${ms}ms\`. The test or hook returned a promise that never resolved.`;

/** Runs a hook or the body of a test, and answers its error if it has one that counts. */
const run = async (runnable, context) => {
  freshQueue();
  state.runnable = runnable;
  state.context = context;
  context.test = runnable;
  let timer;
  let interrupted;
  /** What went wrong in the page behind the first error. */
  const later = [];
  const interrupt = new Promise((_, reject) => {
    interrupted = (error) => {
      interrupted = (other) => later.push(other);
      reject(error);
    };
    state.interrupt = (error) => void interrupted(error);
  });
  interrupt.catch(() => {});
  try {
    const { fn } = runnable;
    let done;
    const callback = fn.length ? new Promise((resolve, reject) => (done = (error) => (error ? reject(toError(error)) : resolve()))) : null;
    let result = journal.runAgain(() => fn.call(context, done));
    if (isPromise(result)) journal.cannotRepeat = true;
    const hasCommands = state.queue.length > 0;
    if (callback) {
      if (hasCommands && isDefined(result) && isPromise(result)) stop('Cypress detected that you returned a promise in a test, but also invoked a done callback.');
      result = callback;
    }
    if (hasCommands && isDefined(result) && !isPromise(result) && !(result instanceof Chainer) && result !== cy) {
      stop(`Cypress detected that you invoked one or more cy commands but returned a different value.\n\nThe return value was:\n\n> ${describeSubject(result)}\n\nBecause cy commands are asynchronous and are queued to be run later, it doesn't make sense to return anything else.\n\nFor convenience, you can also simply omit any return value or return \`undefined\` and Cypress will not error.\n\nIn previous versions of Cypress we automatically detected this and forced the cy commands to be returned. To make things less magical and clearer, we are now throwing an error.`);
    }
    const body = isPromise(result) ? Promise.resolve(result) : null;
    if (body) {
      // Only what no command waits for has a limit of its own.
      const limit = () => {
        pristine.clearTimeout(timer);
        const ms = runnable.timeout();
        const began = pristine.now();
        const check = () => {
          if (state.running.length || (state.current && !state.current.isDone)) return void (timer = pristine.setTimeout(check, ms));
          if (pristine.now() - began >= ms - 1) interrupted(Object.assign(new Error(callback ? NEVER_DONE(ms) : NEVER_RESOLVED(ms)), { name: 'CypressError' }));
          else timer = pristine.setTimeout(check, 10);
        };
        if (ms) timer = pristine.setTimeout(check, ms);
      };
      state.relimit = limit;
      limit();
    }
    await Promise.race([drain(body), interrupt]);
    await page.stable();
    return null;
  } catch (thrown) {
    if (thrown instanceof Skipped) throw thrown;
    let error = heard(withPlace(toError(thrown)), runnable);
    // A listener that lets an error pass is told of the next one too.
    while (!error && later.length) error = heard(withPlace(toError(later.shift())), runnable);
    return error;
  } finally {
    pristine.clearTimeout(timer);
    state.relimit = null;
    state.interrupt = null;
    state.run = {};
  }
};

/** Where in the test the command was written that failed. */
const withPlace = (error) => {
  if (state.current?.written && !error.place) {
    try {
      Object.defineProperty(error, 'place', { value: state.current.written.stack, configurable: true });
    } catch {
      // It stays without.
    }
  }
  return error;
};

const suitesAbove = (suite) => (suite ? [...suitesAbove(suite.parent), suite] : []);

/** What a Mocha reporter of the project hears, in Mocha's words. */
const allSuites = (suite = root) => [suite, ...suite.suites.flatMap((inner) => allSuites(inner))];
const treeOf = (suite, chosen) => ({
  title: suite.title,
  suites: suite.suites.map((inner) => treeOf(inner, chosen)),
  tests: suite.tests.filter((test) => chosen.has(test.index)).map((test) => ({ index: test.index, title: test.title, body: test.body, isPending: test.isPending() || !isForHere(test) })),
});
const inMocha = (value) => (value === undefined || typeof value === 'string' ? value : chai.util.inspect(value));
const tellReporter = (event, { suite, test, hook, error, state }) => {
  if (!window.__everytest_given.isReported) return;
  const { name, message, stack, actual, expected, showDiff } = error ?? {};
  say('reported', {
    event, suite: suite && allSuites().indexOf(suite), test: test?.index, hook: hook?.hookName, state, duration: state && test.duration, attempt: state && test.attempt,
    error: error && { name, message: String(message), stack: String(stack ?? ''), actual: inMocha(actual), expected: inMocha(expected), showDiff },
  });
};

class Run {
  constructor(chosen, report) {
    this.chosen = chosen;
    this.report = report;
    /** Suites that are over, but for the last test. */
    this.ended = [];
  }

  async all() {
    if (window.__everytest_given.isReported) say('reported', { tree: treeOf(root, this.chosen) });
    await this.suite(root);
  }

  skip(test) {
    this.tellEnd();
    tellReporter('pending', { test });
    tellReporter('test', { test });
    if (!this.isBeforeAfter(test)) return this.report.skip(test);
    // The hooks behind it can make it fail, though it does not run.
    this.letGo();
    this.latest = test;
    Object.assign(test, { duration: 0, attempt: 0 });
    this.held = { test, errors: [], attempts: [], steps: [], isSkipped: true };
  }

  /** Whether a hook runs behind this test that it takes the blame for. */
  isBeforeAfter(test) {
    return suitesAbove(test.parent).some((suite) => suite.hooks.after.length && [...suite.allTests()].findLast((one) => this.chosen.has(one.index)) === test);
  }

  isAnyIn(suite) {
    return [...suite.allTests()].some((test) => this.chosen.has(test.index));
  }

  /** Answers the suite whose tests cannot go on, if there is one. */
  async suite(suite) {
    if (!this.isAnyIn(suite)) return;
    const tests = [...suite.allTests()].filter((test) => this.chosen.has(test.index));
    // It was over before the tests moved to another origin. One that was not begins again, with its hooks.
    if (tests.every((test) => resumed.isDone(test))) return;
    const isAwake = (test) => !test.isPending() && isForHere(test);
    // Skipped or not: the hooks in front of it run.
    const first = tests.find((test) => !resumed.isDone(test));
    this.tellEnd();
    tellReporter('suite', { suite });
    if (first) {
      if (suite.hooks.before.length) this.begin(first);
      for (const hook of suite.hooks.before) {
        const error = await this.hook(hook, first);
        if (error) {
          // The first test takes the blame, and no other test of the suite runs.
          await this.finish(first, [error], hook);
          for (const test of tests) if (test !== first) this.report.leave(test);
          for (const last of suite.hooks.after) await this.hook(last, first);
          tellReporter('suite end', { suite });
          return;
        }
      }
    }
    let stopped = null;
    for (const test of suite.tests) {
      if (!this.chosen.has(test.index) || resumed.isDone(test)) continue;
      if (stopped || root.isStopped) this.report.leave(test);
      else if (!isAwake(test)) this.skip(test);
      else stopped = await this.test(test);
    }
    for (const inner of suite.suites) {
      if (stopped) {
        for (const test of inner.allTests()) if (this.chosen.has(test.index)) this.report.leave(test);
      } else stopped = await this.suite(inner);
    }
    // The last test waits for the hooks behind it, as they can still make it fail.
    for (const hook of suite.hooks.after) {
      const error = await this.hook(hook, this.latest ?? first ?? tests.at(-1));
      if (error && this.held) this.held.errors.push(error);
      if (error) break;
    }
    if (!suitesAbove(suite.parent).some((outer) => outer.hooks.after.length && isLastIn(outer, suite, this))) this.letGo();
    this.tellEnd();
    // The end of a test that ran is told before that of its suite.
    if (this.held && !this.held.isTold && !this.held.isSkipped) this.ended.push(suite);
    else tellReporter('suite end', { suite });
    return stopped && stopped !== suite ? stopped : undefined;
  }

  /** A test begins with the first hook that runs for it. */
  begin(test) {
    if (this.latest === test) return;
    this.letGo();
    this.latest = test;
    state.steps = [];
    this.report.begin(test);
  }

  /** Tells how the last test ended, unless a hook behind it can still make it fail. */
  tellEnd() {
    if (!this.held || this.held.isTold) return;
    const { test, errors } = this.held;
    if (this.isBeforeAfter(test)) return;
    this.held.isTold = true;
    this.tellResult(test, errors);
  }

  tellResult(test, errors) {
    const state = errors.length ? 'failed' : 'passed';
    if (!errors.length) tellReporter('pass', { test, state });
    tellReporter('test end', { test, state, error: errors[0] });
  }

  letGo() {
    if (!this.held) return;
    const { test, errors, attempts, steps, isTold, isSkipped } = this.held;
    this.held = null;
    if (!isTold && !(isSkipped && !errors.length)) this.tellResult(test, errors);
    for (const suite of this.ended.splice(0)) tellReporter('suite end', { suite });
    if (isSkipped && !errors.length) return this.report.skip(test);
    if (isSkipped) this.report.begin(test);
    this.report.end(test, errors, attempts, steps);
  }

  async hook(hook, test) {
    state.test = test;
    Cypress.currentRetry = test.attempt ?? 0;
    applySettings(settingsOf({ parent: hook.parent }));
    const context = hook.parent.ctx;
    context.currentTest = test;
    const { steps } = state;
    tellReporter('hook', { test, hook });
    try {
      await noted(steps, `"${hook.hookName}" hook`, 'hook', async (step) => {
        state.steps = step.steps;
        state.hook = hookNumber(hook);
        const error = await run(hook, context).finally(() => (state.hook = null));
        if (error) throw hookError(error, hook);
      });
      tellReporter('hook end', { test, hook });
    } catch (error) {
      if (!(error instanceof Skipped)) tellReporter('fail', { test, hook, error, state: 'failed' });
      return error;
    } finally {
      state.steps = steps;
    }
  }

  /** Runs a test as often as it may be tried. Answers the suite of a hook that failed. */
  async test(test) {
    this.begin(test);
    const attempts = [];
    const suites = suitesAbove(test.parent);
    for (let attempt = journal.isCarrying ? (journal.attempt ?? 0) : resumed.attempt(test); ; attempt++) {
      journal.attempt = attempt;
      test.attempt = attempt;
      test._currentRetry = attempt;
      test.state = undefined;
      test.err = undefined;
      Cypress.currentRetry = attempt;
      state.test = test;
      listeners.test.clear();
      applySettings(settingsOf(test));
      await isolate(test);
      tell('test:before:run', attributesOf(test), test);
      await Promise.all(tell('test:before:run:async', attributesOf(test), test));
      if (!attempt) tellReporter('test', { test });
      let blamed = null;
      const errors = [];
      let isHeld = false;
      const began = pristine.now();
      try {
        for (const suite of suites) {
          for (const hook of suite.hooks.beforeEach) {
            const error = await this.hook(hook, test);
            if (error instanceof Skipped) throw error;
            if (error) {
              errors.push(error);
              blamed = suite;
              break;
            }
          }
          if (blamed) break;
        }
        if (!blamed) {
          applySettings(settingsOf(test));
          const error = await run(test, test.parent.ctx);
          if (error) {
            errors.push(error);
            tellReporter(attempt < retriesOf(test) ? 'retry' : 'fail', { test, error, state: 'failed' });
            if (!isTriedOut && attempt >= retriesOf(test)) isHeld = await journal.hold(test, errors, state.steps);
          }
          if (isTriedOut) {
            await showSteps(test, errors);
            await new Promise((resolve) => (journal.letGo = resolve));
            isHeld = true;
          }
        }
      } catch (skipped) {
        if (!(skipped instanceof Skipped)) throw skipped;
        test.pending = true;
        test.duration = pristine.now() - began;
        tellReporter('pending', { test, state: 'pending' });
        for (const suite of suites.toReversed()) for (const hook of suite.hooks.afterEach) await this.hook(hook, test);
        tellReporter('test end', { test, state: 'pending' });
        this.report.skip(test);
        return;
      }
      test.state = errors.length ? 'failed' : 'passed';
      [test.err] = errors;
      for (const suite of suites.toReversed()) {
        for (const hook of suite.hooks.afterEach) {
          const error = await this.hook(hook, test);
          if (error) {
            errors.push(error);
            blamed ??= suite;
            break;
          }
        }
      }
      test.state = errors.length ? 'failed' : 'passed';
      [test.err] = errors;
      test.duration = pristine.now() - began;
      if (!isHeld) await endOfTest(test, errors);
      const ended = { ...attributesOf(test), state: test.state, err: test.err, duration: test.duration };
      await Promise.all(tell('test:before:after:run:async', ended, test));
      tell('test:after:run', ended, test);
      attempts.push(test.state);
      if (errors.length && attempt < retriesOf(test)) {
        this.report.again(test, errors, state.steps);
        state.steps = [];
        continue;
      }
      this.held = { test, errors, attempts, steps: state.steps };
      return blamed;
    }
  }

  async finish(test, errors) {
    test.state = 'failed';
    await endOfTest(test, errors);
    Object.assign(test, { duration: 0, attempt: 0 });
    this.tellResult(test, errors);
    this.report.end(test, errors, ['failed'], state.steps);
  }
}

/** Whether the file has steps that somebody tries out, a few at a time, and the page stays open in between. */
const isTriedOut = Boolean(window.__everytest_given.isTriedOut);
const showSteps = async (test, errors) => {
  await showPage(test, errors, false);
  say('held', { index: test.index, errors: errors.map(told), steps: state.steps, outcome: null, isWorth: true });
};
/** Runs the next steps in the page as it is. */
const tryNext = async (test) => {
  test.attempt = 0;
  state.test = test;
  state.steps = [];
  applySettings(settingsOf(test));
  const error = await run(test, test.parent.ctx);
  await showSteps(test, error ? [error] : []);
};
if (isTriedOut) {
  const { log } = console;
  console.log = (...given) => {
    log.apply(console, given);
    say('log', { text: given.map((one) => (typeof one === 'string' ? one : describeSubject(one))).join(' ') });
  };
}

/** Whether nothing is left to run in `outer` once `inner` is over. */
const isLastIn = (outer, inner, { chosen }) => {
  const all = [...outer.allTests()].filter((test) => chosen.has(test.index));
  const last = all.at(-1);
  return [...inner.allTests()].includes(last);
};

const attributesOf = (test) => ({ id: `r${test.number}`, title: test.title, titlePath: test.titlePath(), currentRetry: test.attempt, retries: retriesOf(test), type: 'test', body: test.body });

const hooksKnown = [];
/** Hooks are counted in the order in which they run first. */
const hookNumber = (hook) => (hooksKnown.includes(hook) ? 0 : hooksKnown.push(hook), hooksKnown.indexOf(hook) + 1);
const hookError = (error, hook) => {
  if (error instanceof Skipped) return error;
  const suite = hook.parent.title;
  const about = `Because this error occurred during a \`${hook.hookName}\` hook we are skipping ${suite ? `the remaining tests in the current suite: \`${lodash.truncate(suite)}\`` : 'all of the remaining tests.'}`;
  return reworded(error, `${error.message}\n\n${about}`);
};
