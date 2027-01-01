// Stubs, spies and the clock. They are gone when a test begins.

const box = sinon.createSandbox();
/** Lets a stub be named, as it is known by its alias in messages and `cy.get`. */
const nameable = (double, kind) => {
  const known = {
    as(name) {
      if (typeof name !== 'string' || !name) stop(`\`cy.${kind}.as()\` cannot be passed an empty string.`);
      double.__alias = name;
      double.inLog?.set({ alias: name, aliasType: 'agent' });
      double.named?.(name);
      state.aliases.set(name, { chain: [double] });
      if (state.context) state.context[name] = double;
      root.ctx[name] = double;
      return double;
    },
    log: () => double,
  };
  for (const [name, value] of Object.entries(known)) Object.defineProperty(double, name, { value, configurable: true });
  // What a stub answers for certain arguments is one of its own.
  const { withArgs } = double;
  if (withArgs) {
    Object.defineProperty(double, 'withArgs', {
      configurable: true,
      value(...given) {
        const inner = withArgs.apply(this, given);
        return inner.as ? inner : nameable(inner, kind);
      },
    });
  }
  return double;
};
const boxes = {
  stub: (...given) => journal.double(() => logDouble(nameable(box.stub(...given), 'stub'), 'stub', given[0])),
  spy: (...given) => journal.double(() => logDouble(nameable(box.spy(...given), 'spy'), 'spy', given[0])),
  restore() {
    box.restore();
    forgetLog();
  },
};

const time = {
  clock: null,
  options: null,
  window: null,
  document: null,

  start(options) {
    this.options = options;
    this.clock = null;
    this.enter(page.window);
    return this.given;
  },
  /** Stops the clock of a page. In each it begins at the time that the test gave. */
  enter(win) {
    if (!this.options) return;
    const { now = 0, functions } = this.options;
    this.leave();
    const { cancelIdleCallback } = win;
    this.clock = sinon.useFakeTimers({ now, global: win, ...(functions && { toFake: functions }) });
    this.clock.uninstall ??= this.clock.restore;
    if (!functions && isVersion(15)) {
      this.clock.performance.timeOrigin = now;
      if (!isVersion(16)) win.cancelIdleCallback = cancelIdleCallback;
    }
    this.document = win.document;
    this.window = win;
  },
  /** The next page has the same window object, with timers of its own that nobody has stopped. */
  leave() {
    try {
      if (this.window?.document === this.document) this.clock?.uninstall();
    } catch {
      // Its page is gone.
    }
  },
  /** What the test holds stays the same when the page changes. */
  given: {
    get now() {
      return time.clock?.now;
    },
    tick(ms = 0) {
      const now = time.clock.tick(ms);
      logDone('tick', `${ms}ms`, { ...time.shown(), Ticked: `${ms} milliseconds` });
      return now;
    },
    setSystemTime: (now) => time.clock.setSystemTime(now),
    restore() {
      logDone('restore', '', time.shown());
      time.restore();
    },
    uninstall: () => time.restore(),
    details: () => ({ now: time.clock?.now, methods: time.options?.functions }),
  },
  shown: () => ({ Now: time.clock?.now, 'Methods replaced': time.options?.functions ?? ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] }),
  restore() {
    this.leave();
    Object.assign(this, { clock: null, options: null, window: null, document: null });
  },
};

parent('clock', function (now, functions) {
  if (Array.isArray(now)) [now, functions] = [undefined, now];
  if (Object.prototype.toString.call(now) === '[object Date]') now = now.getTime();
  if (now && typeof now === 'object') now = undefined;
  if (functions && !Array.isArray(functions)) functions = undefined;
  if (now !== undefined && typeof now !== 'number') stop(`\`cy.clock()\` only accepts a number or a \`Date\` object for its first argument. You passed: \`${describeSubject(now)}\``);
  const isNew = !time.options;
  this.keeps = isNew ? time.start({ now: now ?? 0, functions }) : time.given;
  if (isNew) logDone('clock', '', time.shown());
  state.aliases.set('clock', { chain: [this.keeps] });
  state.context.clock = this.keeps;
});
parent('tick', async function (ms) {
  if (!time.options) stop('`cy.tick()` cannot be called without first calling `cy.clock()`');
  if (ms !== undefined && typeof ms !== 'number') stop(`\`clock.tick()\`/\`cy.tick()\` only accepts a number as their argument. You passed: \`${describeSubject(ms)}\``);
  time.given.tick(ms ?? 0);
  await breathe();
  this.keeps = time.given;
});
