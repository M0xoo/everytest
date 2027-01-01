// What a test did, so that a run after a fix can carry on from the step it stopped at.
//
// The test's function runs again from its first line, in the same process and with the same pages. Everything it did
// before answers from here at once; from the first step that is not kept on, it is real.
import crypto from 'node:crypto';
import { syncBuiltinESMExports } from 'node:module';
import { current, now } from './current.mjs';

/** Calls that change nothing, so they are asked again rather than believed. */
const READS = new Set(['content', 'cookies', 'expect', 'read', 'screenshot', 'title', 'types_secret', 'url', 'wait_for', 'wait_for_function', 'wait_for_load']);
export const isRead = (action) => READS.has(action);

/** The test took another path than the one it is replaying. */
class Diverged extends Error {}

export class Journal {
  entries = [];
  diverged = false;
  /** The entry that has to succeed for this run to be ahead of the one before. */
  target = 0;
  ahead = false;
  /** The test handed out functions that are called when something happens; what they remember cannot be rebuilt. */
  cannotRepeat = false;
  #kept;
  #next = 0;
  #start;
  #starting;
  #live = false;
  /** What the page had stored when it was last loaded, once something is about to change it. */
  #stored;

  /**
   * `kept` answers first; `goLive` runs once, before the first call that is real. `loadedAt` is how many entries came
   * before the page last loaded a document, and `saved` the milliseconds that getting there took.
   */
  constructor({ kept = [], loadedAt = 0, saved = 0, stored, goLive = async () => {} } = {}) {
    this.#kept = kept;
    this.loadedAt = loadedAt;
    this.saved = saved;
    this.#stored = stored;
    this.#start = goLive;
  }

  get stored() {
    return this.#stored;
  }

  get isReplaying() {
    return this.#next < this.#kept.length;
  }

  /** Does `run` and remembers the outcome, or answers with the one remembered. */
  async perform(key, { read = false, page } = {}, run) {
    const position = this.#next++;
    const kept = this.#kept[position];
    if (this.diverged || (kept && kept.key !== key)) {
      this.diverged = true;
      throw new Diverged('the test changed before the step it stopped at');
    }
    if (kept) {
      this.entries.push(kept);
      page?.restore(kept.url);
      if (kept.error) throw kept.error;
      return kept.result;
    }
    const entry = { key, read, start: 0, end: undefined, page };
    this.entries.push(entry);
    await (this.#starting ??= this.#start().then(() => (this.#live = true)));
    if (page && !read) this.#stored ??= await page.stored();
    entry.start = this.#time();
    try {
      entry.result = await run();
      this.onSuccess?.(position);
      return entry.result;
    } catch (error) {
      entry.error = error;
      throw error;
    } finally {
      entry.end = this.#time();
      entry.url = page?.url();
    }
  }

  /** When a run from the start would have been here. */
  #time() {
    return this.saved + now() - current.test.startedAt;
  }

  /** A page shows another document or address: what came before no longer matters to it. */
  loaded() {
    if (!this.#live) return;
    this.loadedAt = this.entries.findLastIndex((entry) => !entry.read) + 1;
    this.#stored = undefined;
  }

  /**
   * Where a new attempt can start. A changed test builds on everything that had an effect. When the test is the same,
   * what it tests was changed, so the page loads that anew and only what came before the last load is kept.
   */
  resumeAt(testChanged) {
    const { entries } = this;
    if (this.cannotRepeat) return undefined;
    if (testChanged) return { keep: entries.findLastIndex((entry) => !entry.read && !entry.error) + 1 };
    const pages = new Map(entries.filter(({ page }) => page).map(({ page }) => [`${page.session} ${page.id}`, page]));
    if (pages.size > 1) return undefined;
    // Without a page, the last request may have been answered by what is fixed now.
    if (!pages.size) return { keep: Math.max(0, entries.findLastIndex((entry) => !entry.read)) };
    return { keep: this.loadedAt, page: [...pages.values()][0], stored: this.#stored };
  }

  /** The entry that has to succeed for a new attempt to be ahead of this one. */
  get stoppedAt() {
    if (this.target && !this.ahead) return this.target;
    return this.entries.length - (this.entries.at(-1)?.error ? 1 : 0);
  }

  /** Whether it got to the step it had to get past. A step that acts and was given up may still do so later. */
  get isStuck() {
    const entry = this.entries[this.target];
    return Boolean(entry && (entry.read || entry.end !== undefined));
  }
}

// --- time and chance ---

/** Values of clocks and generators, given again in the same order when a test is replayed. */
export class Chance {
  #values = [];
  #next = 0;
  draw(kind, make) {
    const position = this.#next++;
    const known = this.#values[position];
    if (known?.kind === kind) return known.value;
    const value = make();
    // A test that polls a clock would fill the memory.
    if (position < 10_000) this.#values[position] = { kind, value };
    return value;
  }
  rewind() {
    this.#next = 0;
  }
  /** Leaves what has not been drawn again to chance. */
  forgetRest() {
    this.#values.length = Math.min(this.#values.length, this.#next);
  }
}

let source;

/** Takes the time and random values from `chance` while `run` is going on. */
export async function withChance(chance, run) {
  if (!chance) return run();
  install();
  source = chance;
  try {
    return await run();
  } finally {
    source = undefined;
  }
}

function install() {
  if (install.done) return;
  install.done = true;
  const draw = (kind, make) => (source ? source.draw(kind, make) : make());
  const RealDate = Date;
  const time = () => draw('now', now);
  globalThis.Date = new Proxy(RealDate, {
    construct: (target, args, type) => Reflect.construct(target, args.length ? args : [time()], type),
    apply: () => new RealDate(time()).toString(),
    get: (target, name) => (name === 'now' ? time : Reflect.get(target, name)),
  });
  const { random } = Math;
  Math.random = () => draw('random', random);

  const { randomBytes, randomUUID } = crypto;
  const uuid = (options) => draw('uuid', () => randomUUID(options));
  crypto.randomUUID = uuid;
  crypto.randomBytes = (size, callback) => (callback ? randomBytes(size, callback) : Buffer.from(draw(`bytes ${size}`, () => randomBytes(size))));
  syncBuiltinESMExports();
  const web = globalThis.crypto;
  const fill = web.getRandomValues.bind(web);
  const define = (name, value) => Object.defineProperty(web, name, { value, configurable: true, writable: true });
  define('randomUUID', uuid);
  define('getRandomValues', (array) => {
    array.set(draw(`values ${array.length}`, () => fill(array).slice()));
    return array;
  });
}
