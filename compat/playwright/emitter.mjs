// Listeners and waits, shared by pages and contexts.
import { apiCall, current, perform, timeLeft } from './current.mjs';
import { EngineError } from './connection.mjs';

/** Adds Playwright's listener methods; `_listenable` says which events there are. */
export const Emitter = (Base) =>
  class extends Base {
    #listeners = new Map();

    #add(event, listener, once) {
      this._expect(event);
      // Whatever a listener remembers would be missing when the test goes on without its first steps.
      if (current.journal) current.journal.cannotRepeat = true;
      const list = this.#listeners.get(event) ?? [];
      this.#listeners.set(event, [...list, { listener, once }]);
      return this;
    }
    on(event, listener) {
      return this.#add(event, listener, false);
    }
    addListener(event, listener) {
      return this.on(event, listener);
    }
    once(event, listener) {
      return this.#add(event, listener, true);
    }
    off(event, listener) {
      const list = this.#listeners.get(event) ?? [];
      const at = list.findLastIndex((entry) => entry.listener === listener);
      this.#listeners.set(event, list.filter((_, index) => index !== at));
      return this;
    }
    removeListener(event, listener) {
      return this.off(event, listener);
    }
    removeAllListeners(event) {
      if (event) this.#listeners.delete(event);
      else this.#listeners.clear();
      return this;
    }

    /** Tells whoever listens; answers whether anyone did. */
    _emit(event, value) {
      const list = this.#listeners.get(event) ?? [];
      if (list.some(({ once }) => once)) this.#listeners.set(event, list.filter(({ once }) => !once));
      for (const { listener } of list) listener.call(this._api ?? this, value);
      return list.length > 0;
    }

    /** Waits for the first `event` that `accepts` takes. */
    async _next(event, accepts, limit, what) {
      const { promise, resolve, reject } = Promise.withResolvers();
      const listener = async (value) => {
        try {
          if (await accepts(value)) resolve(value);
        } catch (error) {
          reject(error);
        }
      };
      const list = this.#listeners.get(event) ?? [];
      this.#listeners.set(event, [...list, { listener, once: false }]);
      const left = timeLeft(limit);
      const timer = setTimeout(() => reject(new EngineError({ code: 'timeout', message: `no ${what} within ${left}ms` })), Math.min(left, 2 ** 31 - 1));
      try {
        return await promise;
      } finally {
        clearTimeout(timer);
        this.off(event, listener);
      }
    }

    waitForEvent(event, options = {}) {
      const { predicate = () => true, timeout = this._defaults.action } = typeof options === 'function' ? { predicate: options } : options;
      return this._wait(`waitForEvent('${event}')`, event, predicate, timeout, `"${event}" event`);
    }
    /** A step of the test; a later attempt gets the same answer again. */
    _wait(title, event, accepts, timeout, what) {
      // Before anything else the test does next.
      this._expect(event);
      return apiCall(`${this._name}.${title}`, () => perform(title, {}, () => this._next(event, accepts, timeout, what)));
    }
  };
