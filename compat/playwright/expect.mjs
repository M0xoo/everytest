import { inspect, isDeepStrictEqual } from 'node:util';
import { setTimeout as sleep } from 'node:timers/promises';
import { apiCall, current, now, timeLeft, trimStack } from './current.mjs';
import { Locator, pattern } from './locator.mjs';
import { Page, urlMatcher, urlPattern } from './page.mjs';
import { APIResponse, describeResponse } from './request.mjs';

class ExpectError extends Error {
  name = 'ExpectError';
}

const show = (value) => (value?.regex !== undefined ? `/${value.regex}/${value.flags}` : inspect(value, { depth: 6, breakLength: 100 }));

// --- values ---

class Asymmetric {
  constructor(name, args, test) {
    Object.assign(this, { name, args, test });
  }
  [inspect.custom]() {
    return `${this.name}(${this.args.map((arg) => (typeof arg === 'function' ? arg.name : inspect(arg))).join(', ')})`;
  }
}

const isObject = (value) => typeof value === 'object' && value !== null;

/** Equality with asymmetric matchers; unless `strict`, undefined properties and types are ignored. */
function equals(received, expected, strict = false) {
  if (expected instanceof Asymmetric) return expected.test(received);
  if (!isObject(received) || !isObject(expected)) return Object.is(received, expected);
  if (Array.isArray(received) !== Array.isArray(expected)) return false;
  if (strict && Object.getPrototypeOf(received) !== Object.getPrototypeOf(expected)) return false;
  if (Array.isArray(expected)) return received.length === expected.length && expected.every((item, i) => equals(received[i], item, strict));
  const plain = (value) => [Object.prototype, null].includes(Object.getPrototypeOf(value));
  if (!plain(expected) && (received.constructor !== expected.constructor || Object.keys(expected).length === 0)) {
    if (received instanceof Error && expected instanceof Error) return received.message === expected.message;
    return isDeepStrictEqual(received, expected);
  }
  const keys = (value) => Object.keys(value).filter((key) => strict || value[key] !== undefined);
  const [left, right] = [keys(received), keys(expected)];
  return left.length === right.length && right.every((key) => key in received && equals(received[key], expected[key], strict));
}

function contains(received, expected) {
  if (expected instanceof Asymmetric || !isObject(expected) || !isObject(received)) return equals(received, expected);
  if (Array.isArray(expected)) return Array.isArray(received) && received.length === expected.length && expected.every((item, i) => contains(received[i], item));
  if (expected instanceof Date || expected instanceof RegExp) return equals(received, expected);
  return Object.keys(expected).every((key) => key in received && contains(received[key], expected[key]));
}

function property(value, path) {
  let holder = value;
  for (const key of Array.isArray(path) ? path : path.replace(/\[(\w+)\]/g, '.$1').split('.')) {
    if (holder == null || !(key in Object(holder))) return { found: false };
    holder = holder[key];
  }
  return { found: true, value: holder };
}

function thrown(received, expected) {
  let error;
  try {
    received();
    return { pass: false, received: 'no error' };
  } catch (caught) {
    error = caught;
  }
  return { pass: errorMatches(error, expected), received: error };
}

function errorMatches(error, expected) {
  const message = String(error?.message ?? error);
  if (expected === undefined) return true;
  if (typeof expected === 'string') return message.includes(expected);
  if (expected instanceof RegExp) return expected.test(message);
  if (typeof expected === 'function') return error instanceof expected;
  return equals(message, expected.message);
}

const VALUE_MATCHERS = {
  toBe: (a, b) => Object.is(a, b),
  toBeCloseTo: (a, b, digits = 2) => a === b || Math.abs(a - b) < 10 ** -digits / 2,
  toBeDefined: (a) => a !== undefined,
  toBeFalsy: (a) => !a,
  toBeGreaterThan: (a, b) => a > b,
  toBeGreaterThanOrEqual: (a, b) => a >= b,
  toBeInstanceOf: (a, b) => a instanceof b,
  toBeLessThan: (a, b) => a < b,
  toBeLessThanOrEqual: (a, b) => a <= b,
  toBeNaN: (a) => Number.isNaN(a),
  toBeNull: (a) => a === null,
  toBeTruthy: (a) => Boolean(a),
  toBeUndefined: (a) => a === undefined,
  toContain: (a, b) => (typeof a === 'string' ? a.includes(b) : [...a].includes(b)),
  toContainEqual: (a, b) => [...a].some((item) => equals(item, b)),
  toEqual: (a, b) => equals(a, b),
  toHaveLength: (a, b) => a?.length === b,
  toHaveProperty: (a, path, ...value) => {
    const result = property(a, path);
    return result.found && (!value.length || equals(result.value, value[0]));
  },
  toMatch: (a, b) => (b instanceof RegExp ? b.test(a) : a.includes(b)),
  toMatchObject: contains,
  toStrictEqual: (a, b) => equals(a, b, true),
  toThrow: thrown,
  toThrowError: thrown,
};

// --- pages and locators ---

const texts = (value) => (Array.isArray(value) ? value.map(pattern) : pattern(value));
const TEXT = (expected, options = {}) => ({ expected: texts(expected), options });
const STATE = (options = {}) => ({ options });
/** `{ visible: false }` and friends ask for the opposite. */
const TOGGLE = (name) => (options = {}) => ({ options: { ...options, inverted: options[name] === false } });

const LOCATOR_MATCHERS = {
  toBeAttached: TOGGLE('attached'),
  toBeChecked: TOGGLE('checked'),
  toBeDisabled: STATE,
  toBeEditable: TOGGLE('editable'),
  toBeEmpty: STATE,
  toBeEnabled: TOGGLE('enabled'),
  toBeFocused: STATE,
  toBeHidden: STATE,
  toBeInViewport: STATE,
  toBeVisible: TOGGLE('visible'),
  toContainClass: (expected, options = {}) => ({ expected, options }),
  toContainText: TEXT,
  toHaveAccessibleDescription: TEXT,
  toHaveAccessibleErrorMessage: TEXT,
  toHaveAccessibleName: TEXT,
  toHaveAttribute: (name, expected, options) =>
    isObject(expected) && !(expected instanceof RegExp) ? { name, options: expected } : { name, expected: pattern(expected), options },
  toHaveClass: TEXT,
  toHaveCount: (expected, options = {}) => ({ expected, options }),
  toHaveCSS: (name, expected, options = {}) => ({ name, expected: pattern(expected), options }),
  toHaveId: TEXT,
  toHaveJSProperty: (name, expected, options = {}) => ({ name, expected, options }),
  toHaveRole: (expected, options = {}) => ({ expected, options }),
  toHaveText: TEXT,
  toHaveValue: TEXT,
  toHaveValues: TEXT,
  toMatchAriaSnapshot: (expected, options = {}) => ({ expected, options }),
};
const PAGE_MATCHERS = {
  toHaveTitle: TEXT,
  toHaveURL: (expected, options = {}) => ({ expected, options }),
};

async function pageMatcher(subject, name, not, args, defaults) {
  const isLocator = subject instanceof Locator;
  const check = (isLocator ? LOCATOR_MATCHERS : PAGE_MATCHERS)[name](...args);
  const page = isLocator ? subject._page : subject;
  if (name === 'toHaveURL') {
    if (typeof check.expected === 'function') return urlPredicate(page, check, not, defaults);
    check.expected = pattern(urlPattern(check.expected, page.context().options.baseURL));
  }
  const { timeout = defaults.timeout, ...options } = check.options ?? {};
  const title = `expect(${isLocator ? subject : 'page'})${not ? '.not' : ''}.${name}()`;
  if (name === 'toHaveJSProperty') return apiCall(title, () => propertyMatches(subject, check, not, timeout));
  const typing = name === 'toHaveValue' && typeof args[0] === 'string' ? { title, hidden: title, text: args[0] } : undefined;
  return apiCall(title, async () => {
    try {
      await page._call('expect', { ...check, typing, options, target: isLocator ? subject.parts : undefined, matcher: name, not }, timeout);
    } catch (error) {
      if (error.code !== 'timeout') throw error;
      let received = error.message;
      let is_secret = false;
      try {
        ({ received, is_secret } = JSON.parse(error.message));
      } catch {
        // The page itself stopped answering, and says so.
      }
      const shown = (value) => show(is_secret && value !== '' ? '•••' : value);
      const lines = [`${title} failed`, ''];
      if (check.expected !== undefined) lines.push(`Expected: ${not ? 'not ' : ''}${shown(check.expected)}`);
      lines.push(`Received: ${shown(received)}`, `Timeout:  ${timeLeft(timeout) < timeout ? 'end of test' : `${timeout}ms`}`);
      throw new ExpectError(lines.join('\n'));
    }
  });
}

async function propertyMatches(locator, { name, expected }, not, timeout) {
  const read = (element, path) => path.split('.').reduce((value, key) => value?.[key], element);
  const polling = await poll(() => locator.evaluate(read, name, { timeout }), { timeout });
  await polling.until((value) => equals(value, expected) !== not, `the property "${name}", expected ${not ? 'not ' : ''}${show(expected)},`);
}

function urlPredicate(page, check, not, defaults) {
  const matches = urlMatcher(check.expected);
  return poll(async () => matches(await page._call('url', {})), { timeout: check.options.timeout ?? defaults.timeout }).then((get) => get.until((ok) => ok !== not, 'page URL'));
}

const poll = async (read, { timeout, intervals = [0, 20, 50, 100, 100, 250] }) => ({
  async until(done, what) {
    const deadline = now() + timeLeft(timeout);
    for (let attempt = 0; ; attempt++) {
      const value = await read();
      if (done(value)) return value;
      const pause = intervals[Math.min(attempt, intervals.length - 1)];
      if (now() + pause > deadline) throw new ExpectError(`${what} did not match in time\n\nReceived: ${show(value)}`);
      await sleep(pause);
    }
  },
});

// --- expect() ---

function fail(message, soft) {
  const error = new Error(message);
  error.matcherResult = { pass: false, message };
  trimStack(error);
  if (!soft) throw error;
  current.test?.softErrors.push(error);
}

function createExpect(custom = {}, settings = {}) {
  const defaults = () => ({ timeout: settings.timeout ?? current.project?.expect?.timeout ?? 5000 });

  function matchers(received, not, message) {
    const table = {};
    const soft = settings.soft;
    const guard = (run) => async (...args) => {
      try {
        await run(...args);
      } catch (error) {
        if (message) error.message = `${message}\n\n${error.message}`;
        if (!soft || !current.test) throw error;
        current.test.softErrors.push(error);
      }
    };

    const names = received instanceof Locator ? LOCATOR_MATCHERS : received instanceof Page ? PAGE_MATCHERS : {};
    for (const name of Object.keys(names)) table[name] = guard((...args) => pageMatcher(received, name, not, args, defaults()));

    if (received instanceof APIResponse) {
      const title = `expect(response)${not ? '.not' : ''}.toBeOK()`;
      table.toBeOK = guard(() => apiCall(title, async () => {
        if (received.ok() === not) throw new ExpectError(`${title} failed\n\nReceived: ${await describeResponse(received)}`);
      }));
    }

    for (const [name, test] of Object.entries(VALUE_MATCHERS)) {
      if (table[name]) continue;
      table[name] = (...args) => {
        const outcome = test(received, ...args);
        const pass = isObject(outcome) ? outcome.pass : outcome;
        if (pass !== not) return;
        const lines = [message, `expect(received)${not ? '.not' : ''}.${name}(${args.length ? 'expected' : ''})`, ''];
        if (args.length) lines.push(`Expected: ${not ? 'not ' : ''}${args.map(show).join(', ')}`);
        lines.push(`Received: ${show(isObject(outcome) ? outcome.received : received)}`);
        fail(lines.filter((line) => line !== undefined).join('\n'), soft);
      };
    }

    table.toPass = guard(async ({ timeout = 0, intervals = [100, 250, 500, 1000] } = {}) => {
      const deadline = now() + timeLeft(timeout);
      for (let attempt = 0; ; attempt++) {
        try {
          await received();
          if (!not) return;
        } catch (error) {
          if (not) return;
          const pause = intervals[Math.min(attempt, intervals.length - 1)];
          if (now() + pause > deadline) throw error;
          await sleep(pause);
        }
      }
    });

    for (const [name, matcher] of Object.entries(custom)) {
      table[name] = guard(async (...args) => {
        const context = { isNot: not, promise: '', utils: { printReceived: show, printExpected: show, matcherHint: (hint) => `expect().${hint}()` }, equals };
        const result = await matcher.call(context, received, ...args);
        if (result.pass === not) throw new Error(result.message());
      });
    }
    return table;
  }

  function settled(promise, not, message, rejects) {
    return new Proxy({}, {
      get: (_, name) => async (...args) => {
        const outcome = await Promise.resolve(typeof promise === 'function' ? promise() : promise).then((value) => ({ value }), (error) => ({ error }));
        if (rejects !== 'error' in outcome) fail(`expected the promise to ${rejects ? 'reject, but it resolved' : `resolve, but it rejected: ${outcome.error}`}`, settings.soft);
        else if (rejects && /^toThrow/.test(name)) {
          if (errorMatches(outcome.error, args[0]) === not) fail(`expected the rejection ${not ? 'not ' : ''}to match ${show(args[0])}\n\nReceived: ${outcome.error}`, settings.soft);
        } else return matchers(rejects ? outcome.error : outcome.value, not, message)[name](...args);
      },
    });
  }

  const expect = (received, options) => {
    const message = typeof options === 'string' ? options : options?.message;
    return {
      ...matchers(received, false, message),
      not: matchers(received, true, message),
      resolves: Object.assign(settled(received, false, message, false), { not: settled(received, true, message, false) }),
      rejects: Object.assign(settled(received, false, message, true), { not: settled(received, true, message, true) }),
    };
  };

  expect.poll = (read, options = {}) => {
    const { message, timeout = defaults().timeout, intervals } = typeof options === 'string' ? { message: options } : options;
    const polled = (not) =>
      new Proxy({ not: not ? undefined : polled(true) }, {
        get: (own, name) => own[name] ?? ((...args) =>
          apiCall(`expect.poll().${name}()`, async () => {
            let failure;
            const hard = createExpect(custom);
            const attempt = async () => {
              const value = await read();
              try {
                await (not ? hard(value, message).not : hard(value, message))[name](...args);
                return true;
              } catch (error) {
                failure = error;
                return false;
              }
            };
            const polling = await poll(attempt, { timeout, intervals });
            await polling.until(Boolean, 'the polled value').catch(() => {
              throw failure;
            });
          })),
      });
    return polled(false);
  };
  expect.soft = (received, options) => createExpect(custom, { ...settings, soft: true })(received, options);
  expect.configure = (options) => createExpect(custom, { ...settings, ...options });
  expect.extend = (matchers) => {
    Object.assign(custom, matchers);
    return createExpect({ ...custom }, settings);
  };

  const asymmetric = (name, test) => (...args) => new Asymmetric(name, args, (value) => test(value, ...args));
  const PRIMITIVES = new Map([[String, 'string'], [Number, 'number'], [Boolean, 'boolean'], [Function, 'function'], [BigInt, 'bigint'], [Symbol, 'symbol']]);
  const both = {
    arrayContaining: (value, items) => Array.isArray(value) && items.every((item) => value.some((other) => equals(other, item))),
    objectContaining: (value, part) => isObject(value) && Object.keys(part).every((key) => key in value && equals(value[key], part[key])),
    stringContaining: (value, text) => typeof value === 'string' && value.includes(text),
    stringMatching: (value, regex) => typeof value === 'string' && new RegExp(regex).test(value),
    closeTo: (value, number, digits) => VALUE_MATCHERS.toBeCloseTo(value, number, digits),
  };
  expect.not = {};
  for (const [name, test] of Object.entries(both)) {
    expect[name] = asymmetric(name, test);
    expect.not[name] = asymmetric(`not.${name}`, (...args) => !test(...args));
  }
  expect.any = asymmetric('any', (value, type) => (PRIMITIVES.has(type) ? typeof value === PRIMITIVES.get(type) : value instanceof type));
  expect.anything = asymmetric('anything', (value) => value != null);
  return expect;
}

export const expect = createExpect();
