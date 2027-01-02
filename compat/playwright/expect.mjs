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

const tag = (value) => Object.prototype.toString.call(value);
const hasFields = (value) => tag(value) === '[object Object]' || (isObject(value) && !Array.isArray(value) && !(value instanceof Error) && Object.keys(value).length > 0);

/**
 * Whether two values mean the same. Fields that are undefined count as missing, unless `exact`. With `typed`, classes
 * have to be the same and lists are compared exactly; with `part`, what is received may have more fields.
 */
function agree(received, expected, way) {
  const isTest = [received instanceof Asymmetric, expected instanceof Asymmetric];
  if (isTest[0] !== isTest[1]) return isTest[0] ? received.test(expected) : expected.test(received);
  if (Object.is(received, expected)) return true;
  if (way.part && hasFields(expected)) return Object.keys(expected).every((key) => isObject(received) && key in received && agree(received[key], expected[key], way));
  if (!isObject(received) || !isObject(expected) || tag(received) !== tag(expected)) return false;
  if (way.typed && Object.getPrototypeOf(received) !== Object.getPrototypeOf(expected)) return false;
  if (received instanceof Error && expected instanceof Error) return received.message === expected.message;
  if (received instanceof Set || received instanceof Map) {
    const inside = { ...way, exact: false };
    const same = received instanceof Set ? (a, b) => agree(a, b, inside) : (a, b) => agree(a[0], b[0], inside) && agree(a[1], b[1], inside);
    return received.size === expected.size && [...received].every((a) => [...expected].some((b) => same(a, b)));
  }
  if (!Array.isArray(expected) && tag(expected) !== '[object Object]') return isDeepStrictEqual(received, expected);
  if (Array.isArray(expected) && way.typed) way = { ...way, exact: true };
  const mayMiss = (value) => !way.exact && (value === undefined || (value instanceof Asymmetric && value.test(undefined)));
  return [...new Set([...Object.keys(received), ...Object.keys(expected)])].every((key) => {
    if (!Object.hasOwn(received, key)) return mayMiss(expected[key]);
    if (!Object.hasOwn(expected, key)) return mayMiss(received[key]);
    return agree(received[key], expected[key], way);
  });
}

const equals = (received, expected, strict = false) => agree(received, expected, { exact: strict, typed: strict });

function need(name, isRight, needed, value) {
  if (!isRight) throw new TypeError(`${name}() needs ${needed}, not ${show(value)}`);
}

function property(value, path) {
  need('toHaveProperty', value != null, 'an object', value);
  need('toHaveProperty', typeof path === 'string' || (Array.isArray(path) && path.length), 'a path', path);
  let holder = value;
  for (const key of Array.isArray(path) ? path : path.replace(/\[(\w+)\]/g, '.$1').split('.')) {
    if (holder == null || !(key in Object(holder))) return { found: false };
    holder = holder[key];
  }
  return { found: true, value: holder };
}

function thrown(received, expected) {
  need('toThrow', typeof received === 'function', 'a function', received);
  let error;
  try {
    received();
    errorMatches(undefined, expected);
    return { pass: false, received: 'no error' };
  } catch (caught) {
    error = caught;
  }
  return { pass: errorMatches(error, expected), received: error };
}

function errorMatches(error, expected) {
  const message = typeof error?.message === 'string' ? error.message : String(error);
  if (expected === undefined) return true;
  if (typeof expected === 'string') return message.includes(expected);
  if (expected instanceof RegExp) return expected.test(message);
  if (typeof expected === 'function') return error instanceof expected;
  if (expected instanceof Asymmetric) return expected.test(error);
  need('toThrow', isObject(expected), 'a text, a regular expression, a class or an error', expected);
  const isKind = !(error instanceof Error && expected instanceof Error) || expected.constructor.name === 'Error' || error instanceof expected.constructor;
  return isKind && typeof expected.message === 'string' && error?.message === expected.message;
}

const isNumber = (value) => typeof value === 'number' || typeof value === 'bigint';
const ordered = (name, holds) => (a, b) => {
  for (const value of [a, b]) need(name, isNumber(value), 'numbers', value);
  return holds(a, b);
};
const isClose = (a, b, digits = 2) => a === b || Math.abs(a - b) < 10 ** -digits / 2;

const VALUE_MATCHERS = {
  toBe: (a, b) => Object.is(a, b),
  toBeCloseTo: (a, b, digits) => {
    for (const value of [a, b]) need('toBeCloseTo', typeof value === 'number', 'numbers', value);
    return isClose(a, b, digits);
  },
  toBeDefined: (a) => a !== undefined,
  toBeFalsy: (a) => !a,
  toBeGreaterThan: ordered('toBeGreaterThan', (a, b) => a > b),
  toBeGreaterThanOrEqual: ordered('toBeGreaterThanOrEqual', (a, b) => a >= b),
  toBeInstanceOf: (a, b) => a instanceof b,
  toBeLessThan: ordered('toBeLessThan', (a, b) => a < b),
  toBeLessThanOrEqual: ordered('toBeLessThanOrEqual', (a, b) => a <= b),
  toBeNaN: (a) => Number.isNaN(a),
  toBeNull: (a) => a === null,
  toBeTruthy: (a) => Boolean(a),
  toBeUndefined: (a) => a === undefined,
  toContain: (a, b) => {
    if (typeof a !== 'string') return [...a].indexOf(b) !== -1;
    need('toContain', typeof b === 'string', 'a text to look for in a text', b);
    return a.includes(b);
  },
  toContainEqual: (a, b) => [...a].some((item) => equals(item, b)),
  toEqual: (a, b) => equals(a, b),
  toHaveLength: (a, b) => {
    need('toHaveLength', typeof a?.length === 'number', 'something with a length', a);
    need('toHaveLength', Number.isSafeInteger(b) && b >= 0, 'a whole number', b);
    return a.length === b;
  },
  toHaveProperty: (a, path, ...value) => {
    const result = property(a, path);
    return result.found && (!value.length || equals(result.value, value[0]));
  },
  toMatch: (a, b) => {
    need('toMatch', typeof a === 'string', 'a text', a);
    need('toMatch', typeof b === 'string' || b instanceof RegExp, 'a text or a regular expression', b);
    return typeof b === 'string' ? a.includes(b) : b.test(a);
  },
  toMatchObject: (a, b) => {
    for (const value of [a, b]) need('toMatchObject', isObject(value), 'objects', value);
    return agree(a, b, { part: true });
  },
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
          const isMatch = errorMatches(outcome.error, args[0]) && outcome.error instanceof Error;
          if (isMatch === not) fail(`expected the rejection ${not ? 'not ' : ''}to match ${show(args[0])}\n\nReceived: ${outcome.error}`, settings.soft);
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

  /** With `isRight` for what it is made with, and `isKind` for what neither it nor its opposite fits. */
  const asymmetric = (name, test, needed, isRight = () => true, isKind = () => true) => (not) => (...args) => {
    need(`expect.${name}`, isRight(args[0]), needed, args[0]);
    return new Asymmetric(`${not ? 'not.' : ''}${name}`, args, (value) => isKind(value) && test(value, ...args) !== not);
  };
  const PRIMITIVES = new Map([[String, 'string'], [Number, 'number'], [Boolean, 'boolean'], [Function, 'function'], [BigInt, 'bigint'], [Symbol, 'symbol'], [Object, 'object']]);
  const isText = (value) => typeof value === 'string';
  const isClass = (value) => typeof value === 'function';
  const isA = (value, type) => (PRIMITIVES.has(type) ? typeof value === PRIMITIVES.get(type) : value instanceof type);
  const both = {
    arrayContaining: asymmetric('arrayContaining', (value, items) => items.length === 0 || (Array.isArray(value) && items.every((item) => value.some((other) => equals(other, item)))), 'a list', Array.isArray),
    arrayOf: asymmetric('arrayOf', (value, each) => Array.isArray(value) && value.every((item) => (isClass(each) ? isA(item, each) : equals(item, each)))),
    objectContaining: asymmetric('objectContaining', (value, part) => Object.keys(part).every((key) => value !== null && key in value && equals(value[key], part[key])), 'an object', isObject, (value) => typeof value === 'object' && !Array.isArray(value)),
    stringContaining: asymmetric('stringContaining', (value, text) => isText(value) && value.includes(text), 'a text', isText),
    stringMatching: asymmetric('stringMatching', (value, regex) => isText(value) && new RegExp(regex).test(value), 'a text or a regular expression', (value) => isText(value) || value instanceof RegExp),
    closeTo: asymmetric('closeTo', isClose, 'a number', (value) => typeof value === 'number', (value) => typeof value === 'number'),
  };
  expect.not = {};
  for (const [name, make] of Object.entries(both)) {
    expect[name] = make(false);
    expect.not[name] = make(true);
  }
  expect.any = asymmetric('any', isA, 'a class', isClass)(false);
  expect.anything = asymmetric('anything', (value) => value != null)(false);
  return expect;
}

export const expect = createExpect();
