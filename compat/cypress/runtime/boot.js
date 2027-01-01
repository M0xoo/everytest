// Begins: takes what the worker says about the project, loads the tests and runs those that were chosen.

const given = window.__everytest_given;
Object.assign(config, { values: given.config, files: given.files, major: given.major, browser: given.browser });
Object.assign(Cypress, { version: given.version, spec: given.spec, browser: given.browser, platform: given.platform, arch: given.arch, testingType: component ? 'component' : 'e2e' });

/** What was done before the tests moved to another origin. */
const resumed = {
  known: given.resumed ?? { leads: {} },
  isDone(test) {
    return this.known.test !== undefined && test.index < this.known.test;
  },
  attempt(test) {
    return this.known.test === test.index ? this.known.attempt : 0;
  },
  list() {
    return { leads: this.known.leads, sessions: [...sessions], values: { env: config.values.env, expose: config.values.expose } };
  },
};
for (const [key, session] of given.resumed?.sessions ?? []) sessions.set(key, session);

const told = (error) => ({ name: error.name, message: String(error.message), stack: String(error.stack ?? ''), place: error.place ?? null });
const report = {
  begin: (test) => say('begin', { index: test.index }),
  end: (test, errors, attempts, steps) => say('end', { index: test.index, errors: errors.map(told), attempts, steps, outcome: journal.outcome(errors) }),
  skip: (test) => say('skip', { index: test.index }),
  leave: (test) => say('leave', { index: test.index }),
  again: (test, errors, steps) => say('again', { index: test.index, errors: errors.map(told), steps }),
};

const suitesOf = ({ parent }) => (parent.root ? [] : [...suitesOf(parent), { title: parent.title, written: parent.written.stack }]);
/** The tests of the file that was loaded, for the worker to choose from. */
window.__everytest_list = () => {
  const only = hasOnly;
  return JSON.stringify({
    only,
    errors: loadErrors.splice(0).map(told),
    tests: numbered().map((test) => ({ titles: test.titlePath(), written: test.written.stack, suites: suitesOf(test), isPending: test.isPending() || !isForHere(test), retries: retriesOf(test) })),
  });
};
/** Forgets the tests, so that those of the next file can be read. */
window.__everytest_forget = (spec) => {
  Cypress.spec = spec;
  Object.assign(root, { suites: [], tests: [], hooks: { before: [], beforeEach: [], afterEach: [], after: [] }, settings: {} });
  current = root;
  hasOnly = false;
  listeners.file.clear();
};
const ownCommands = new Map(commands);
/** Reads the tests of the file anew, for one of them to be carried on. Answers its code of before and of now. */
window.__everytest_read_again = async (index, scripts) => {
  const before = numbered()[index]?.body ?? '';
  window.__everytest_forget(Cypress.spec);
  if (component) backToSupport();
  else {
    for (const name of commands.keys()) {
      if (ownCommands.has(name)) continue;
      delete cy[name];
      delete Chainer.prototype[name];
    }
    commands.clear();
    for (const [name, definition] of ownCommands) commands.set(name, definition);
  }
  chance.rewind();
  chance.depth = 1;
  if (component) await page.frame.contentWindow.__everytest_import(...scripts).catch((error) => loadErrors.push(toError(error)));
  else for (const src of scripts) await new Promise((next) => document.body.append(Object.assign(document.createElement('script'), { src, onload: next, onerror: next })));
  chance.depth = 0;
  return JSON.stringify({ before, now: numbered()[index]?.body ?? null, error: loadErrors.splice(0)[0]?.message ?? null });
};
window.__everytest_carry_on = (index, hasTestChanged, isFollowed) => {
  follows = isFollowed;
  const problem = journal.carryOn(hasTestChanged);
  if (problem) return problem;
  // From here on the hooks after the test are those of the run that carries it on.
  journal.letGo = () => {};
  listeners.test.clear();
  new Run(new Set([index]), report).all().then(() => say('over'), (error) => say('broken', { errors: [told(toError(error))] }));
  return null;
};
window.__everytest_try_next = (index) => void tryNext(numbered()[index]).catch((error) => say('broken', { errors: [told(toError(error))] }));
window.__everytest_let_go = () => journal.letGo();
window.__everytest_run = async (chosen) => {
  const all = numbered();
  chance.depth = 0;
  journal.startedAt = pristine.now();
  if (loadErrors.length) {
    if (setting('screenshotOnRunFailure') !== false) await call('failed', { titles: ['An uncaught error was detected outside of a test'], attempt: 0, hasPicture: true }).catch(() => {});
    return say('broken', { errors: loadErrors.map((error) => told(fromTest(error, false))) });
  }
  if (!component) page.renew();
  tell('run:start');
  try {
    await new Run(new Set(chosen), report).all();
  } catch (error) {
    return say('broken', { errors: [told(toError(error))] });
  }
  void all;
  say('over');
};

if (isBridge) enterBridge();
