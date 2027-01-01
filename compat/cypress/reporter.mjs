// Lets a Mocha reporter of the project hear of a file's tests, as Cypress has it hear.
import { EventEmitter } from 'node:events';
import Module, { createRequire } from 'node:module';
import { join, resolve } from 'node:path';

/** Those that come with Cypress. What they print EveryTest prints in its own way. */
const INCLUDED = ['spec', 'dot', 'nyan', 'tap', 'landing', 'list', 'progress', 'json', 'json-stream', 'min', 'doc', 'markdown', 'xunit', 'html', 'junit', 'teamcity'];

const callables = new WeakMap();
/** A class that older reporters can build on as on a function: `Base.call(this, runner)`. */
const callable = (made) => {
  if (!/^class\b/.test(Function.prototype.toString.call(made))) return made;
  if (!callables.has(made)) {
    const both = new Proxy(made, { apply: (_, self, given) => void Object.assign(self, Reflect.construct(made, given, self.constructor)) });
    for (const one of [made, both]) callables.set(one, both);
  }
  return callables.get(made);
};

/** Since Mocha 12 its reporters are classes and its files give what they make by name. In the Mocha of Cypress neither is so. */
const load = Module._load;
Module._load = function (name, ...more) {
  const given = load.call(this, name, ...more);
  if (name === 'mocha' && given?.reporters) {
    for (const [called, made] of Object.entries(given.reporters)) given.reporters[called] = callable(made);
  }
  if (!/^mocha\/lib\//.test(name) || given?.[Symbol.toStringTag] !== 'Module') return given;
  const [[called, made], ...others] = Object.entries(given);
  if (others.length || typeof made !== 'function') return given;
  const shown = callable(made);
  shown[called] ??= shown;
  return shown;
};

export const reporterOf = ({ root, config: { reporter } }) => {
  if (typeof reporter === 'function') return reporter;
  if (!reporter || INCLUDED.includes(reporter)) return null;
  const from = createRequire(join(root, 'package.json'));
  const problems = [];
  for (const name of [resolve(root, reporter), reporter]) {
    try {
      const found = from(name);
      return found.default ?? found;
    } catch (error) {
      problems.push(error);
    }
  }
  const real = problems.find(({ code, message }) => code !== 'MODULE_NOT_FOUND' || !message.includes(reporter)) ?? problems.at(-1);
  throw new Error(`Error loading the reporter: ${reporter}\n\nIt was looked for in ${root} and its node_modules.\n\n${real.message}`);
};

const SLOW = 10000;
class Suite {
  type = 'suite';
  _timeout = 2000;
  pending = false;
  ctx = {};
  _beforeAll = [];
  _beforeEach = [];
  _afterEach = [];
  _afterAll = [];
  constructor({ title, suites, tests }, parent, known) {
    Object.assign(this, { title, root: !parent, file: null });
    Object.defineProperty(this, 'parent', { value: parent, enumerable: false });
    known.suites.push(this);
    this.tests = tests.map((test) => new Test(test, this, known));
    this.suites = suites.map((suite) => new Suite(suite, this, known));
  }
  titlePath() {
    return this.parent ? [...this.parent.titlePath(), this.title] : [];
  }
  fullTitle() {
    return this.titlePath().join(' ');
  }
  isPending() {
    return this.pending;
  }
  slow() {
    return SLOW;
  }
  timeout() {
    return 0;
  }
  retries() {
    return -1;
  }
  eachTest(callback) {
    for (const test of this.tests) callback(test);
    for (const suite of this.suites) suite.eachTest(callback);
  }
  total() {
    let count = 0;
    this.eachTest(() => count++);
    return count;
  }
}
class Test {
  type = 'test';
  state = 'skipped';
  attempt = 0;
  constructor({ index, title, body, isPending }, parent, known) {
    Object.assign(this, { title, body, pending: isPending });
    Object.defineProperty(this, 'parent', { value: parent, enumerable: false });
    known.tests.set(index, this);
  }
  titlePath() {
    return [...this.parent.titlePath(), this.title];
  }
  fullTitle() {
    return this.titlePath().join(' ');
  }
  isPending() {
    return this.pending || undefined;
  }
  isFailed() {
    return this.state === 'failed';
  }
  isPassed() {
    return this.state === 'passed';
  }
  slow() {
    return SLOW;
  }
  timeout() {
    return 0;
  }
  currentRetry() {
    return this.attempt;
  }
  retries() {
    return this.attempt;
  }
}

/** The runner that the reporter of one file listens to. */
export class Runner extends EventEmitter {
  known = { suites: [], tests: new Map() };
  /** A reporter may put its own in place of it, which then counts for itself. */
  stats = { suites: 0, tests: 0, passes: 0, pending: 0, failures: 0 };
  counted = this.stats;
  failures = 0;
  open = [];

  constructor(Reporter, reporterOptions, tree, file) {
    super();
    this.suite = new Suite(tree, null, this.known);
    Object.assign(this.suite, { file, type: undefined });
    this.total = this.suite.total();
    this.setMaxListeners(0);
    this.reporter = new Reporter(this, { reporterOptions: reporterOptions ?? {} });
    this.suite.type = 'suite';
    this.counted.start = new Date();
    this.emit('start');
  }

  hear({ event, suite, test: index, hook, error, state, duration, attempt }) {
    const test = this.known.tests.get(index);
    if (event === 'suite') {
      const begun = this.known.suites[suite];
      // The tests can go on in another page.
      if (this.open.includes(begun)) return;
      this.open.push(begun);
      if (!begun.root) this.counted.suites++;
      this.emit('suite', begun);
      return;
    }
    if (event === 'suite end') {
      const ended = this.known.suites[suite];
      this.open = this.open.filter((one) => one !== ended);
      this.emit('suite end', ended);
      return;
    }
    if (state) Object.assign(test, { state, attempt, duration: Math.round(duration) });
    if (error) test.err = error;
    else if (state === 'passed') delete test.err;
    if (event === 'pending') {
      this.counted.pending++;
      Object.assign(test, { pending: true, state: 'pending' });
    }
    if (event === 'pass') this.counted.passes++;
    if (event === 'fail') this.counted.failures++;
    if (event === 'test end') {
      this.counted.tests++;
      test.final = true;
    }
    const about = hook ? Object.create(test, { title: { value: `"${hook}" hook${event === 'fail' ? ` for "${test.title}"` : ''}`, enumerable: true }, hookName: { value: hook }, ...(event !== 'fail' && { type: { value: 'hook' } }) }) : test;
    this.emit(event, about, ...(event === 'fail' ? [error] : []));
  }

  /** Answers what the reporter counted, once it has written what it writes. */
  async end() {
    for (const suite of this.open.toReversed()) this.hear({ event: 'suite end', suite: this.known.suites.indexOf(suite) });
    // A test that a failed hook left out is not pending, also one that is marked.
    for (const test of this.known.tests.values()) if (test.state === 'skipped') test.pending = false;
    this.counted.end = new Date();
    this.counted.duration = this.counted.end - this.counted.start;
    this.emit('end');
    if (this.reporter.done) await new Promise((written) => this.reporter.done(this.failures, written));
    return this.stats;
  }
}
