// What a test did, so that a run after a fix can carry on from the command it stopped at.
//
// The test runs again from its first hook, next to the page as it is. A command that was done before hands on what it
// gave then. Callbacks do run again, as the rest of the test needs what they remember. From the first command that is
// not kept on, all is real.

/** Commands that change nothing, so they are done again rather than believed. */
const READS = new Set(['as', 'debug', 'each', 'end', 'fixture', 'getAllCookies', 'getAllLocalStorage', 'getAllSessionStorage', 'getCookie', 'getCookies', 'log', 'pause', 'readFile', 'screenshot', 'spread', 'then', 'within', 'wrap']);
const CALLS_BACK = new Set(['each', 'spread', 'then', 'within']);
/** What a page hears when a test acts on it without a command. */
const DONE_BY_HAND = ['change', 'click', 'input', 'keydown', 'mousedown', 'pointerdown', 'submit'];

const isRead = ({ name, definition }) => Boolean(definition?.isQuery || definition?.check) || READS.has(name);

/** What a callback of our `mount` was given: it does one thing to the page, which is not done again. */
const mountOf = ({ args }) => args.find((one) => typeof one === 'function' && one.mounts)?.mounts;
/** What a component was given, by our `mount` or by a command of the project around it. */
const givenTo = (command) => (component ? (mountOf(command) ?? (command.definition?.isOwn ? null : command.args)) : null);
/** Whether a component that is there has what it would be given now. Only what every test shares and plain data can tell. */
const isSame = (one, other) => {
  if (Object.is(one, other)) return true;
  if (!one || !other || typeof one !== 'object' || typeof other !== 'object' || one.__v_raw || other.__v_raw) return false;
  const isPlain = (value) => Array.isArray(value) || !Object.getPrototypeOf(value) || !Object.getPrototypeOf(Object.getPrototypeOf(value));
  const names = Object.keys(one);
  return isPlain(one) && isPlain(other) && names.length === Object.keys(other).length && names.every((name) => Object.hasOwn(other, name) && isSame(one[name], other[name]));
};

const signOf = ({ name, args }) => {
  const plain = (_, value) => {
    if (typeof value === 'function') return 'a function';
    if (isRegExp(value)) return String(value);
    return isElements(value) || isWindow(value) || isDocument(value) ? 'a part of the page' : value;
  };
  try {
    return `${name} ${JSON.stringify(args.map((one) => plain('', one)), plain)}`;
  } catch {
    return name;
  }
};

const journal = {
  /** The milliseconds after which a test that fails is kept, or null. */
  after: isBridge ? null : (window.__everytest_given.keepAfter ?? null),
  entries: [],
  /** Those of the time before, which answer first. */
  kept: [],
  isLive: true,
  isCarrying: false,
  /** The entry that has to be done for this time to be ahead of the one before. */
  target: 0,
  isAhead: false,
  hasDiverged: false,
  /** Why, if it is not that the test has other commands. */
  why: null,
  /** The test did something that would happen twice. */
  cannotRepeat: false,
  /** What came before the hooks of the test itself. */
  base: null,
  saved: 0,
  startedAt: 0,
  /** The page that was loaded last, as it was then, and how many entries came before. */
  page: null,
  loadedAt: 0,
  doubles: [],
  doublesMade: 0,
  asks: new Map(),
  settled: null,
  letGo() {},

  get isReplaying() {
    return this.entries.length < this.kept.length;
  },
  now() {
    return this.saved + pristine.now() - this.startedAt;
  },

  /** A test that is tried again does everything again but the hooks before it. Answers whether it goes on in the page of before. */
  beginTry() {
    if (this.isCarrying && this.kept.length > this.base) return true;
    if (!this.isCarrying) this.base ??= this.entries.length;
    this.entries.length = Math.min(this.entries.length, this.base);
    this.cannotRepeat = false;
    this.doubles = [];
    return false;
  },

  /** Does what a command does and remembers it, or has it answer as before. */
  async step(command, list, at, work) {
    if (this.after === null) return work();
    const given = givenTo(command);
    const key = given ? command.name : signOf(command);
    let entry = this.kept[this.entries.length];
    if (given && entry?.given && !isSame(entry.given, given)) {
      this.why = 'the test gives its component something that is not what it has';
      entry = { key: null };
    }
    if (this.hasDiverged || (entry && entry.key !== key)) {
      this.hasDiverged = true;
      stop('the test changed before the command it stopped at', { isFinal: true });
    }
    if (!entry) await this.goLive();
    const isKept = Boolean(entry);
    command.isRemembered = isKept;
    const isMount = Boolean(mountOf(command));
    entry ??= { key, given, isRead: !isMount && isRead(command), isWhole: isMount || (!CALLS_BACK.has(command.name) && !isAssertion(command)), start: this.now(), size: 0 };
    const index = this.entries.push(entry) - 1;
    command.entry = entry;
    if (entry.isDone) return recall(command, entry, list, at);
    if (command.name === 'origin') this.cannotRepeat = true;
    try {
      if (isKept && command.name === 'within') state.subjects.set(command.chain, [...(this.asks.get(command.chain) ?? chainOf(command.chain))]);
      if (isKept && entry.hasActed && entry.isWhole) await recall(command, entry, list, at);
      else await work();
      entry.isDone = true;
      this.keep(command, entry);
      if (index >= this.target) this.getAhead();
    } finally {
      entry.end = this.now();
      entry.size = this.entries.length - index - 1;
    }
  },
  keep(command, entry) {
    const chain = chainOf(command.chain);
    entry.asks = [...chain];
    entry.route = command.route;
    try {
      entry.gave = subjectOf(chain);
    } catch {
      entry.gave = undefined;
    }
  },
  /** The command itself is done, and only what is said behind it is still open. */
  acted(command) {
    if (this.after === null || !command.entry || command.entry.isDone) return;
    command.entry.hasActed = true;
    this.keep(command, command.entry);
  },

  getAhead() {
    this.isAhead = true;
    pristine.clearTimeout(this.timer);
  },

  /** Before the first command that is real. */
  async goLive() {
    if (this.isLive || this.isReplaying) return;
    this.isLive = true;
    chance.forgetRest();
    this.doubles.length = Math.min(this.doubles.length, this.doublesMade);
    // Going on for longer than it takes to get here again would be slower than starting over.
    this.timer = pristine.setTimeout(() => state.interrupt?.(new CypressError('it got no further')), this.patience);
    const { reloads } = this;
    this.reloads = null;
    if (reloads) await this.load(reloads);
  },
  async load({ address, local, session, cookies, opens }) {
    const win = page.window;
    this.isLoading = true;
    try {
      page.come();
      localStorage.clear();
      sessionStorage.clear();
      Object.assign(localStorage, local);
      Object.assign(sessionStorage, session);
      await call('clearCookies', {});
      await call('setCookies', { cookies: await cookies });
      page.visiting = { onBeforeLoad: opens, timeout: setting('pageLoadTimeout') };
      History.prototype.replaceState.call(win.history, null, '', address);
      win.location.reload();
      await page.stable();
    } finally {
      page.visiting = null;
      this.isLoading = false;
    }
  },
  /** A page shows another document or address: what came before no longer matters to it. */
  loaded(win) {
    if (this.after === null || !this.isLive || this.isLoading) return;
    this.loadedAt = this.entries.findLastIndex((entry) => !entry.isRead) + 1;
    this.page = { address: win.location.href, local: { ...localStorage }, session: { ...sessionStorage }, cookies: call('cookies', {}), opens: page.visiting?.onBeforeLoad };
    this.page.cookies.catch(() => {});
  },
  /** There is no page any more. */
  left() {
    if (this.after === null || !this.isLive) return;
    this.loadedAt = this.entries.findLastIndex((entry) => !entry.isRead) + 1;
    this.page = null;
  },

  /**
   * Where the test can go on. A changed test builds on everything that had an effect. When the test is the same, what it
   * tests was changed, so the page loads that anew and only what came before the last load is kept.
   */
  resume(hasTestChanged) {
    const { entries } = this;
    if (this.cannotRepeat || page.elsewhere) return null;
    let reloads = hasTestChanged ? null : this.page;
    let keep = this.loadedAt;
    if (hasTestChanged) keep = entries.findLastIndex((entry) => !entry.isRead && (entry.isDone || entry.hasActed)) + 1;
    else if (!reloads) keep = Math.max(0, entries.findLastIndex((entry) => !entry.isRead));
    // One that did not come to its end begins again.
    const open = entries.findIndex((entry, index) => index < keep && entry.isWhole && !entry.isDone && !entry.hasActed);
    if (open >= 0) [keep, reloads] = [open, null];
    for (let index = 0; index < keep; index++) if (entries[index].isWhole && entries[index].isDone) keep = Math.max(keep, index + 1 + entries[index].size);
    const kept = entries.slice(0, keep).map((entry, index) => (entry.isDone && index + entry.size >= keep ? { ...entry, isDone: false, hasActed: false } : entry));
    return { kept, reloads, saves: keep ? (entries[keep - 1].end ?? entries[keep - 1].start) : 0 };
  },
  isWorthKeeping() {
    const resume = this.after !== null && this.resume(true);
    return Boolean(resume) && resume.saves >= this.after;
  },
  stoppedAt() {
    if (this.isCarrying && !this.isAhead) return this.target;
    return this.entries.length - (this.entries.length && !this.entries.at(-1).isDone ? 1 : 0);
  },

  /** Gets ready to run the test once more. Answers why that cannot be, if so. */
  carryOn(hasTestChanged) {
    const resume = this.resume(hasTestChanged);
    if (!resume) return 'the test did something that would happen twice';
    if (resume.saves < this.after) return 'that is as quick as carrying on';
    const target = this.stoppedAt();
    Object.assign(this, {
      patience: (this.entries[target]?.start ?? this.entries.at(-1)?.end ?? 0) + 500, repeated: hasTestChanged ? null : Math.max(0, target - resume.kept.length),
      kept: resume.kept, reloads: resume.reloads, saved: resume.saves, startedAt: pristine.now(), target, entries: [], isLive: false, isCarrying: true, isAhead: false, doublesMade: 0,
    });
    this.asks.clear();
    return null;
  },
  /** How it went this time, for the worker. */
  outcome(errors) {
    pristine.clearTimeout(this.timer);
    if (!this.isCarrying) return null;
    let problem = null;
    if (this.hasDiverged || this.isReplaying) problem = this.why ?? 'the test changed before the step it stopped at';
    else if (errors.length && !this.isAhead) problem = this.entries.length > this.target ? 'it stopped at the same step again' : 'an earlier step failed when it was done again';
    return { problem, stuck: problem === 'it stopped at the same step again', repeated: this.repeated };
  },
  /** Leaves a test that failed where it is, until it is carried on or let go. Answers whether it did. */
  async hold(test, errors, steps) {
    if (this.after === null) return false;
    const outcome = this.outcome(errors);
    const isWorth = this.isWorthKeeping();
    if (!isWorth && !outcome?.problem) return false;
    test.state = 'failed';
    [test.err] = errors;
    if (!outcome?.problem) await endOfTest(test, errors);
    const letGo = new Promise((resolve) => (this.letGo = resolve));
    say('held', { index: test.index, errors: errors.map(told), steps, outcome, isWorth });
    await letGo;
    return true;
  },

  /** Runs code of the test that runs again when it is carried on, and sees whether it changes the page itself. */
  runAgain(work, mayFollow = false) {
    if (this.after === null) return work();
    let win;
    try {
      win = page.frame?.contentWindow;
      void win.document.body;
    } catch {
      win = null;
    }
    if (!win) return chance.during(work);
    let hasActed = false;
    const act = () => (hasActed = true);
    const observer = new win.MutationObserver(() => {});
    observer.observe(win.document, { subtree: true, childList: true, attributes: true, characterData: true });
    for (const name of DONE_BY_HAND) win.addEventListener(name, act, true);
    try {
      return chance.during(work);
    } finally {
      const look = () => {
        if (hasActed || observer.takeRecords().length) this.cannotRepeat = true;
        observer.disconnect();
        for (const name of DONE_BY_HAND) win.removeEventListener(name, act, true);
      };
      // A component shows a little later what was done to it.
      if (component && mayFollow) this.settled = new Promise((resolve) => pristine.setTimeout(resolve)).then(look);
      else look();
    }
  },
  /** The stubs and spies of code that runs again are those that the page already has. */
  double(make) {
    if (this.after === null || !chance.isOpen) return make();
    const index = this.doublesMade++;
    return (this.doubles[index] ??= make());
  },
};

/** Has a command answer as it did. */
const recall = async (command, entry, list, at) => {
  command.step.kept = entry.isDone;
  const open = assertionsBehind(list, at).filter(({ isDone }) => !isDone);
  const looksAgain = ({ args: [look] }) => {
    if (typeof look !== 'function') return;
    state.isAsserting = true;
    try {
      look.call(state.context, entry.gave);
    } catch {
      // It held then, and the page has moved on.
    } finally {
      state.isAsserting = false;
    }
  };
  command.assertions = open;
  if (entry.isDone) for (const assertion of open) assertion.isDone = true;
  const callsBack = !mountOf(command) && (CALLS_BACK.has(command.name) || (command.definition?.isOwn !== true && !command.definition?.isQuery && !command.definition?.isOverwritten && command.args.some((one) => typeof one === 'function')));
  if (isAssertion(command)) looksAgain(command);
  else if (callsBack) {
    try {
      await runAction(command, list, at);
    } catch (error) {
      if (journal.hasDiverged || entry.size) throw error;
    }
  } else {
    journal.entries.push(...journal.kept.slice(journal.entries.length, journal.entries.length + entry.size));
    const handler = command.args.findLast((one) => typeof one === 'function');
    if (entry.route) {
      command.route = entry.route;
      if (handler) entry.route.handler = handler;
    }
    if (command.name === 'visit' && journal.reloads?.opens) journal.reloads.opens = command.args.find((one) => one?.onBeforeLoad)?.onBeforeLoad;
  }
  command.subject = entry.gave;
  state.subjects.set(command.chain, [entry.gave]);
  journal.asks.set(command.chain, entry.asks);
  if (entry.isDone) open.forEach(looksAgain);
  else if (open.length) await runAssertions(command, open);
};

// --- time and chance ---

/** Values of clocks and generators, given again in the same order when a test is carried on. */
const chance = {
  values: [],
  next: 0,
  depth: 0,
  get isOpen() {
    return this.depth > 0;
  },
  during(work) {
    this.depth++;
    try {
      return work();
    } finally {
      this.depth--;
    }
  },
  draw(kind, make) {
    if (!this.isOpen) return make();
    const position = this.next++;
    const known = this.values[position];
    if (known?.kind === kind) return known.value;
    const value = make();
    if (position < 10_000) this.values[position] = { kind, value };
    return value;
  },
  rewind() {
    this.next = 0;
  },
  forgetRest() {
    this.values.length = Math.min(this.values.length, this.next);
  },
  install(win = window) {
    const { Date: RealDate, Math, crypto } = win;
    const now = () => this.draw('now', () => RealDate.now());
    win.Date = new Proxy(RealDate, {
      construct: (target, args, type) => Reflect.construct(target, args.length ? args : [now()], type),
      apply: () => new RealDate(now()).toString(),
      get: (target, name) => (name === 'now' ? now : Reflect.get(target, name)),
    });
    const { random } = Math;
    Math.random = () => this.draw('random', random);
    const uuid = crypto.randomUUID?.bind(crypto);
    const fill = crypto.getRandomValues.bind(crypto);
    if (uuid) crypto.randomUUID = () => this.draw('uuid', uuid);
    crypto.getRandomValues = (array) => {
      array.set(this.draw(`values ${array.length}`, () => fill(array).slice()));
      return array;
    };
  },
};
if (journal.after !== null) {
  chance.install();
  // The test files are read next.
  chance.depth = 1;
}
