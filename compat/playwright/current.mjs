// What is running right now. API objects read it to report calls and respect the test's deadline.
import { AsyncLocalStorage } from 'node:async_hooks';
import { fileURLToPath } from 'node:url';

const steps = new AsyncLocalStorage();
/** Whether what runs is a part of a call. */
const inCall = new AsyncLocalStorage();

/** The real time; a test that is replayed sees the time of its first run. */
export const now = Date.now;

export const current = { connection: null, config: null, project: null, test: null, limit: null, journal: null, debug: false, hookInfo: null, lastInfo: null };

/** Milliseconds a call may take: its own limit, but never past the end of the test. */
export function timeLeft(limit) {
  const untilDeadline = current.test ? Math.max(1, current.test.deadline - now()) : Infinity;
  const left = Math.min(limit || Infinity, untilDeadline);
  return Number.isFinite(left) ? Math.ceil(left) : 24 * 60 * 60 * 1000;
}

/** Tells the engine what this worker does from now on, and how many milliseconds that may still take. Nothing may take for ever. */
export const doing = (what, left = Infinity) => current.connection.send({ doing: { what, left: Number.isFinite(left) ? Math.max(0, Math.round(left)) : null } });

/** Before code of the user's that may never wait: the engine has to know what it is busy with. */
export async function told() {
  if (current.connection.isBehind) await current.connection.caughtUp();
}

/** Does `work` for as long as `time`, which `test.setTimeout()` can change meanwhile. Zero is no limit. */
export async function within(time, exceeded, work) {
  const began = now();
  const before = current.limit;
  let timer;
  let expire;
  const expired = new Promise((_, reject) => (expire = reject));
  const set = (time) => {
    clearTimeout(timer);
    const left = time ? began + time - now() : Infinity;
    doing(time ? exceeded(time) : '', left);
    if (time) timer = setTimeout(() => expire(new Error(`${exceeded(time)}.`)), left);
  };
  current.limit = set;
  set(time);
  try {
    await told();
    return await Promise.race([work(), expired]);
  } finally {
    clearTimeout(timer);
    current.limit = before;
    doing('Cleaning up');
  }
}

/** Records `run` in the test's timeline, nested under the step it happens in. */
export async function record(title, kind, run) {
  const test = current.test;
  if (!test) return run();
  const isCall = kind === 'call';
  if (isCall && !inCall.getStore() && !test.goesOn) await pause();
  const entry = { title, kind, start: now() - test.startedAt, duration: 0, error: null, steps: [] };
  (steps.getStore() ?? test.steps).push(entry);
  const kept = current.journal?.isReplaying;
  const began = performance.now();
  try {
    return await steps.run(entry.steps, () => inCall.run(isCall || inCall.getStore(), run));
  } catch (error) {
    entry.error = String(error?.message ?? error).split('\n')[0];
    throw error;
  } finally {
    if (kept && current.journal?.isReplaying) entry.kept = true;
    entry.duration = Math.round((performance.now() - began) * 10) / 10;
  }
}

/** Waits until somebody at the terminal says to go on, if they want to go step by step. */
export async function pause() {
  const { test } = current;
  if (!test || !current.debug) return;
  const [, frame = ''] = trimStack(new Error()).stack.split('\n');
  const [, where, line] = /(file:[^()]+|\/[^()]+):(\d+):\d+/.exec(frame) ?? [];
  if (where) test.goesOn = await current.connection.pause(where.startsWith('file:') ? fileURLToPath(where) : where, Number(line));
}

/** Something a test does to the world, which is not done twice when the test is replayed. */
export function perform(key, details, run) {
  return current.journal ? current.journal.perform(key, details, run) : run();
}

/** Points an error at the test's code instead of ours. */
export function trimStack(error) {
  if (typeof error?.stack !== 'string') return error;
  const here = new URL('.', import.meta.url).href;
  const lines = error.stack.split('\n');
  const first = lines.findIndex((line) => /^\s+at /.test(line));
  if (first < 0) return error;
  const frames = lines.slice(first).filter((line) => !line.includes(here) && !line.includes('node:'));
  error.stack = [`${error.name}: ${error.message}`, ...frames].join('\n');
  return error;
}

/** What a call throws that waited in vain. */
export class TimeoutError extends Error {
  name = 'TimeoutError';
}

/** Runs an API call: recorded, and failing with a stack that starts at the caller. */
export async function apiCall(title, run) {
  const caller = new Error();
  try {
    return await record(title, 'call', run);
  } catch (error) {
    if (error?.name !== 'EngineError' && error?.name !== 'ExpectError') throw error;
    const Failure = error.code === 'timeout' ? TimeoutError : Error;
    const failure = new Failure(error.name === 'EngineError' ? `${title}: ${error.message}` : error.message);
    failure.name = Failure.name;
    failure.matcherResult = error.matcherResult;
    failure.stack = caller.stack;
    throw trimStack(failure);
  }
}

/** Fails for options that would be left out. */
export function refuse(title, options) {
  const names = Object.keys(options).filter((name) => options[name] !== undefined && options[name] !== false);
  if (!names.length) return;
  throw new Error(`${title} with the option${names.length > 1 ? 's' : ''} "${names.join('", "')}" is not supported by EveryTest yet`);
}

/** Makes missing members fail loudly, so an unported test never passes by accident. `onUse` hears of every use. */
export function strictApi(object, name, onUse) {
  return new Proxy(object, {
    get(target, property) {
      if (typeof property === 'string' && property !== 'then') onUse?.();
      if (property in target || typeof property === 'symbol' || property === 'then' || property === 'toJSON') {
        const value = target[property];
        return typeof value === 'function' ? value.bind(target) : value;
      }
      return () => {
        throw new Error(`${name}.${property}() is not supported by EveryTest yet`);
      };
    },
  });
}
