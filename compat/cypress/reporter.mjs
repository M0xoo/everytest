// Lets a Mocha reporter of the project hear of a file's tests, as Cypress has it hear.
import { EventEmitter } from 'node:events';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';

/** Those that come with Cypress. What they print EveryTest prints in its own way. */
const INCLUDED = ['spec', 'dot', 'nyan', 'tap', 'landing', 'list', 'progress', 'json', 'json-stream', 'min', 'doc', 'markdown', 'xunit', 'html', 'junit', 'teamcity'];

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
  pending = false;
  ctx = {};
  _beforeAll = [];
  _beforeEach = [];
  _afterEach = [];
  _afterAll = [];
  constructor({ title, suites, tests }, parent, known) {
    Object.assign(this, { title, root: !parent });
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
    return this.pending;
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
  stats = { suites: 0, tests: 0, passes: 0, pending: 0, failures: 0 };
  failures = 0;
  open = [];

  constructor(Reporter, reporterOptions, tree, file) {
    super();
    this.suite = new Suite(tree, null, this.known);
    this.suite.file = file;
    this.total = this.suite.total();
    this.setMaxListeners(0);
    this.reporter = new Reporter(this, { reporterOptions: reporterOptions ?? {} });
    this.stats.start = new Date();
    this.emit('start');
  }

  hear({ event, suite, test: index, hook, error, state, duration, attempt }) {
    const test = this.known.tests.get(index);
    if (event === 'suite') {
      const begun = this.known.suites[suite];
      // The tests can go on in another page.
      if (this.open.includes(begun)) return;
      this.open.push(begun);
      if (!begun.root) this.stats.suites++;
      this.emit('suite', begun);
      return;
    }
    if (event === 'suite end') {
      const ended = this.known.suites[suite];
      this.open = this.open.filter((one) => one !== ended);
      this.emit('suite end', ended);
      return;
    }
    if (state) Object.assign(test, { state, attempt, duration });
    if (error) test.err = error;
    else if (state === 'passed') delete test.err;
    if (event === 'pending') {
      this.stats.pending++;
      Object.assign(test, { pending: true, state: 'pending' });
    }
    if (event === 'pass') this.stats.passes++;
    if (event === 'fail') this.stats.failures++;
    if (event === 'test end') {
      this.stats.tests++;
      test.final = true;
    }
    const about = hook ? Object.create(test, { title: { value: `"${hook}" hook${event === 'fail' ? ` for "${test.title}"` : ''}`, enumerable: true }, hookName: { value: hook }, ...(event !== 'fail' && { type: { value: 'hook' } }) }) : test;
    this.emit(event, about, ...(event === 'fail' ? [error] : []));
  }

  /** Answers what the reporter counted, once it has written what it writes. */
  async end() {
    for (const suite of this.open.toReversed()) this.hear({ event: 'suite end', suite: this.known.suites.indexOf(suite) });
    this.stats.end = new Date();
    this.stats.duration = this.stats.end - this.stats.start;
    this.emit('end');
    if (this.reporter.done) await new Promise((written) => this.reporter.done(this.failures, written));
    return this.stats;
  }
}
