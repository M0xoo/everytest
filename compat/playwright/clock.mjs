// `page.clock`: the time that the pages of a context think it is.
import { readFileSync } from 'node:fs';
import { apiCall, current, now } from './current.mjs';

const CLOCK = readFileSync(new URL('clock.js', import.meta.url), 'utf8');

/** Milliseconds of a point in time, given as a date, a number or a text. */
function point(value) {
  const time = new Date(value).getTime();
  if (Number.isNaN(time)) throw new Error(`Invalid date: ${value}`);
  return time;
}

/** Milliseconds of a span, given as a number or as `ss`, `mm:ss` or `hh:mm:ss`. */
function span(value) {
  if (typeof value === 'number') return value;
  const parts = value.split(':');
  const isValid = parts.length <= 3 && parts.every((part) => /^\d+$/.test(part) && (parts.length === 1 || part < 60));
  if (!isValid) throw new Error(`Clock only understands numbers, 'mm:ss' and 'hh:mm:ss', not '${value}'`);
  return parts.reduce((all, part) => all * 60 + Number(part), 0) * 1000;
}

export class Clock {
  #context;
  constructor(context) {
    this.#context = context;
  }
  install({ time } = {}) {
    return this.#change('install', () => (time == null ? null : point(time)));
  }
  setFixedTime(time) {
    return this.#change('setFixedTime', () => point(time));
  }
  setSystemTime(time) {
    return this.#change('setSystemTime', () => point(time));
  }
  pauseAt(time) {
    return this.#change('pauseAt', () => point(time));
  }
  fastForward(time) {
    return this.#change('fastForward', () => span(time));
  }
  runFor(time) {
    return this.#change('runFor', () => span(time));
  }
  resume() {
    return this.#change('resume', () => null);
  }
  #change(kind, read) {
    return apiCall(`clock.${kind}()`, async () => {
      // It is about this very moment, which a later attempt does not have.
      if (current.journal) current.journal.cannotRepeat = true;
      const call = { kind, value: read(), at: now() };
      const change = `async (call) => { ${CLOCK}\nawait globalThis.__everytestClock.perform(call); }`;
      // New documents get there call by call, too.
      await this.#context._addToDocuments(`${CLOCK}\nglobalThis.__everytestClock.begin(${JSON.stringify(call)});`, async (page) => {
        for (const frame of page.frames()) await page._call('evaluate', { function: change, argument: call, ...frame._within });
      });
    });
  }
}
