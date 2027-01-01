// What a page logged, asked for and got wrong so far.
import { current } from './current.mjs';
import { loaded } from './loader.mjs';

/** How much of each kind is remembered. */
const ROOM = 200;

/** The methods that ask for it, and what has to be watched from the start for them. */
const NEEDS = { consoleMessages: 'console', pageErrors: 'pageerror', requests: 'request' };

/** The events that every page has to tell, as a file of the tests asks for what came before. */
export function neededEvents() {
  const sources = [...loaded.values()];
  return Object.keys(NEEDS).filter((method) => sources.some((source) => source.includes(`.${method}`))).map((method) => NEEDS[method]);
}

export class History {
  #entries = [];
  /** How many documents the page has shown. */
  #documents = 0;

  note(event, value) {
    if (!Object.values(NEEDS).includes(event)) return;
    const same = this.#entries.filter((entry) => entry.event === event);
    if (same.length === ROOM) this.#entries.splice(this.#entries.indexOf(same[0]), 1);
    this.#entries.push({ event, value, document: this.#documents });
  }

  turn() {
    this.#documents++;
  }

  read(method, { filter = 'since-navigation' } = {}) {
    this.#cannotRepeat();
    const isAll = method === 'requests' || filter === 'all';
    const wanted = this.#entries.filter(({ event, document }) => event === NEEDS[method] && (isAll || document === this.#documents));
    return wanted.map(({ value }) => value);
  }

  clear(method) {
    this.#cannotRepeat();
    this.#entries = this.#entries.filter(({ event }) => event !== NEEDS[method]);
  }

  /** It would be shorter when the test goes on without its first steps. */
  #cannotRepeat() {
    if (current.journal) current.journal.cannotRepeat = true;
  }
}
