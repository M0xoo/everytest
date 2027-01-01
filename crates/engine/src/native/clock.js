// Time in a page as the test wants it: a clock that can be stopped, moved and set.
// Every call of the test arrives here as `{ kind, value, at }`, where `at` is when it was made. A new document gets
// all earlier ones again and so arrives at the same time.
(() => {
  if (globalThis.__everytestClock) return;
  const { setTimeout: later, clearTimeout: cancel, Date: RealDate } = globalThis;
  const realNow = RealDate.now;
  const timers = new Map();
  let lastId = 1e12;
  /** Milliseconds since the clock began. What `Date` shows is `offset` more, or `fixed`. */
  let ticks = 0;
  let offset = realNow();
  let fixed;
  /** When the clock was last brought up to date, by the real one; nothing while it stands still. */
  let anchor = realNow();
  let isPaused = false;
  let alarm;
  let isFiring = false;
  let origin = offset;
  let hasBegun = false;

  const wall = () => fixed ?? Math.trunc(offset + ticks);

  function add(kind, callback, delay, given) {
    if (typeof callback !== 'function' && kind !== 'Timeout' && kind !== 'Interval') throw new TypeError(`Failed to execute 'request${kind}'`);
    follow();
    delay = Number(delay);
    if (!(delay > 0) || delay > 2 ** 31 - 1) delay = 0;
    // One that starts the next one at once would never come to an end.
    if (kind === 'Interval' || isFiring) delay = Math.max(1, delay);
    const id = ++lastId;
    timers.set(id, { id, kind, callback, given, delay, at: ticks + delay });
    arm();
    return id;
  }

  const remove = (id) => {
    if (timers.delete(Number(id))) arm();
  };

  function next(end) {
    let first;
    for (const timer of timers.values()) {
      if (timer.at <= end && (!first || timer.at < first.at || (timer.at === first.at && timer.id < first.id))) first = timer;
    }
    return first;
  }

  function fire(timer) {
    ticks = Math.max(ticks, timer.at);
    if (timer.kind === 'Interval') timer.at = ticks + timer.delay;
    else timers.delete(timer.id);
    isFiring = true;
    try {
      if (timer.kind === 'AnimationFrame') timer.callback(ticks);
      else if (timer.kind === 'IdleCallback') timer.callback({ didTimeout: false, timeRemaining: () => 0 });
      else if (typeof timer.callback === 'function') timer.callback.apply(globalThis, timer.given);
      else (0, eval)(String(timer.callback));
    } finally {
      isFiring = false;
    }
  }

  /** Goes on with the real clock, if it does. Timers are left to the alarm. */
  function follow() {
    if (anchor === undefined) return;
    const now = realNow();
    ticks += Math.max(0, now - anchor);
    anchor = now;
  }

  function arm() {
    if (alarm !== undefined) cancel(alarm);
    alarm = undefined;
    const due = anchor === undefined ? undefined : next(Infinity);
    if (!due) return;
    follow();
    alarm = later(ring, Math.max(0, due.at - ticks));
  }

  function ring() {
    alarm = undefined;
    follow();
    const due = next(ticks);
    try {
      if (due) fire(due);
    } finally {
      arm();
    }
  }

  /** Calls every timer up to `end`, and lets what waits for each go on. */
  async function advance(end) {
    let failure;
    for (let due = next(end); due; due = next(end)) {
      try {
        fire(due);
      } catch (error) {
        failure ??= { error };
      }
      await new Promise((resolve) => later(resolve));
    }
    ticks = Math.max(ticks, end);
    if (failure) throw failure.error;
  }

  /** Moves to `end` as a computer does that slept: whatever was due is called once. */
  function skip(end) {
    for (const timer of timers.values()) if (timer.at < end) timer.at = end;
    return advance(end);
  }

  const operations = {
    install(time) {
      if (time !== null) offset = time - ticks;
    },
    setSystemTime(time) {
      fixed = undefined;
      offset = time - ticks;
    },
    setFixedTime(time) {
      fixed = time;
    },
    async runFor(span) {
      await advance(ticks + span);
    },
    async fastForward(span) {
      await skip(ticks + span);
    },
    async pauseAt(time) {
      const span = time - Math.trunc(offset + ticks);
      if (span < 0) throw new Error('Cannot fast-forward to the past');
      isPaused = true;
      await skip(ticks + span);
    },
    resume() {
      isPaused = false;
    },
  };
  let turn = Promise.resolve();

  async function perform({ kind, value }) {
    follow();
    // It stands still while it is moved.
    anchor = undefined;
    arm();
    try {
      await operations[kind](value);
    } finally {
      if (!isPaused) anchor = realNow();
      arm();
    }
  }

  Object.defineProperty(globalThis, '__everytestClock', {
    value: {
      /** For our own waiting, which goes on whatever the test does to the clock. */
      real: { setTimeout: later.bind(globalThis), requestAnimationFrame: requestAnimationFrame.bind(globalThis), now: performance.now.bind(performance) },
      perform: (call) => (turn = turn.catch(() => {}).then(() => perform(call))),
      /** For a new document, which has no timers yet that would have to be called. */
      begin({ kind, value, at }) {
        if (!hasBegun) [anchor, offset, origin, hasBegun] = [at, at, at, true];
        if (anchor !== undefined) ticks += Math.max(0, at - anchor);
        if (kind === 'runFor' || kind === 'fastForward') ticks += value;
        else if (kind === 'pauseAt') ticks = Math.max(ticks, value - offset);
        else operations[kind](value);
        isPaused ||= kind === 'pauseAt';
        anchor = isPaused ? undefined : at;
      },
    },
  });

  // --- what pages see ---

  function ClockDate(...given) {
    follow();
    if (!new.target) return new RealDate(wall()).toString();
    return Reflect.construct(RealDate, given.length ? given : [wall()], new.target);
  }
  Object.defineProperties(ClockDate, Object.getOwnPropertyDescriptors(RealDate));
  Object.defineProperty(ClockDate, 'name', { value: 'Date' });
  ClockDate.now = () => (follow(), wall());
  ClockDate.toString = () => RealDate.toString();
  ClockDate.prototype.constructor = ClockDate;
  globalThis.Date = ClockDate;

  const { DateTimeFormat } = Intl;
  Intl.DateTimeFormat = new Proxy(DateTimeFormat, {
    construct(target, given, newTarget) {
      const format = Reflect.construct(target, given, newTarget);
      const { format: write } = format;
      const parts = format.formatToParts;
      Object.defineProperty(format, 'format', { value: (date) => write(date ?? ClockDate.now()) });
      Object.defineProperty(format, 'formatToParts', { value: (date) => parts.call(format, date ?? ClockDate.now()) });
      return format;
    },
    apply: (_, __, given) => new Intl.DateTimeFormat(...given),
  });

  globalThis.setTimeout = (callback, delay, ...given) => add('Timeout', callback, delay, given);
  globalThis.setInterval = (callback, delay, ...given) => add('Interval', callback, delay, given);
  globalThis.clearTimeout = remove;
  globalThis.clearInterval = remove;
  globalThis.requestAnimationFrame = (callback) => (follow(), add('AnimationFrame', callback, 16 - (ticks % 16), []));
  globalThis.cancelAnimationFrame = remove;
  if (globalThis.requestIdleCallback) {
    globalThis.requestIdleCallback = (callback, options) => add('IdleCallback', callback, Math.min(options?.timeout ?? 50, timers.size ? 50 : 0), []);
    globalThis.cancelIdleCallback = remove;
  }
  Object.defineProperty(performance, 'now', { value: () => (follow(), ticks), configurable: true });
  Object.defineProperty(performance, 'timeOrigin', { get: () => origin, configurable: true });
})();
