// Fixtures: values tests ask for by name, set up on demand and torn down in reverse.
import { current, strictApi } from './current.mjs';
import { devices } from './devices.mjs';
import { Browser } from './page.mjs';
import { APIRequestContext, REQUEST_OPTIONS, request } from './request.mjs';

const option = (value) => [value, { option: true }];

/** Everything a test can use without extending. */
const BUILT_IN = {
  ...Object.fromEntries(
    [
      'acceptDownloads', 'baseURL', 'bypassCSP', 'clientCertificates', 'colorScheme', 'deviceScaleFactor', 'extraHTTPHeaders', 'geolocation',
      'hasTouch', 'httpCredentials', 'ignoreHTTPSErrors', 'isMobile', 'javaScriptEnabled', 'locale', 'offline', 'permissions', 'proxy',
      'serviceWorkers', 'storageState', 'timezoneId', 'userAgent', 'actionTimeout', 'navigationTimeout', 'testIdAttribute', 'contextOptions',
      // Recording is always on in our own timeline, so these change nothing a test can see.
      'trace', 'video', 'screenshot', 'launchOptions', 'headless', 'channel',
    ].map((name) => [name, option(undefined)]),
  ),
  // Ours: `false` lets tests share a browser context that is reset in between.
  isolate: option(true),
  viewport: option({ width: 1280, height: 720 }),
  browserName: [({ defaultBrowserType }, use) => use(defaultBrowserType), { option: true }],
  defaultBrowserType: option('chromium'),

  browser: [async ({}, use) => use(new Browser({ viewport: { width: 1280, height: 720 }, ...current.project.use })), { scope: 'worker' }],
  context: async ({ browser, ...options }, use) => {
    const context = await browser.newContext(settingsOf(options));
    current.test.errorSources.push(() => context.errors);
    await use(context);
    await context.close();
  },
  page: async ({ context }, use) => use(await context.newPage()),
  playwright: [async ({}, use) => use(strictApi({ request, devices }, 'playwright')), { scope: 'worker' }],
  request: async (options, use) => {
    const context = await APIRequestContext.open(options);
    await use(context);
    await context.dispose();
  },
};
const CONTEXT_OPTIONS = Object.keys(BUILT_IN).filter((name) => Array.isArray(BUILT_IN[name]) && BUILT_IN[name][1].option && name !== 'contextOptions');
/** What a context is opened with: `contextOptions` go before what is usual, and what somebody set goes before them. */
function settingsOf({ contextOptions, ...options }) {
  const set = Object.entries(options).filter(([name, value]) => value !== undefined && value !== BUILT_IN[name]?.[0]);
  return { ...options, ...contextOptions, ...Object.fromEntries(set) };
}
/** Built-in fixtures that take whole groups of options, which their parameters cannot spell out. */
const NEEDS = { context: ['browser', 'contextOptions', ...CONTEXT_OPTIONS], request: REQUEST_OPTIONS };

const INHERITED = {};

function definition(name, declared, previous) {
  const [value, settings] = Array.isArray(declared) && declared.length === 2 && typeof declared[1] === 'object' && declared[1] !== null &&
    ['option', 'auto', 'scope', 'timeout', 'title', 'box'].some((key) => key in declared[1])
    ? declared
    : [declared, INHERITED];
  return {
    name, value, previous,
    scope: settings.scope ?? previous?.scope ?? 'test',
    auto: settings.auto ?? previous?.auto ?? false,
    timeout: settings === INHERITED ? previous?.timeout : settings.timeout,
    option: settings.option ?? previous?.option ?? false,
    needs: typeof value === 'function' ? ((!previous && NEEDS[name]) || parameterNames(value)) : [],
  };
}

const EMPTY = new Map();
const extended = new WeakMap();

/** `table` with one more layer on top. The same layers give the same definitions, which is how tests share worker fixtures. */
function extend(table, layer, add) {
  if (!extended.has(table)) extended.set(table, new WeakMap());
  const known = extended.get(table);
  if (!known.has(layer)) {
    const next = new Map(table);
    for (const [name, declared] of Object.entries(layer)) add(next, name, declared);
    known.set(layer, next);
  }
  return known.get(layer);
}

const declare = (table, name, declared) => table.set(name, definition(name, declared, table.get(name)));

function configure(table, name, value) {
  const known = table.get(name);
  if (value !== undefined && (known?.option || !known)) table.set(name, definition(name, [value, { option: true }], known));
}

/** The fixtures visible to a test, by name. Later layers wrap earlier ones. */
export function resolveFixtures(layers, projectUse, suiteUses) {
  let table = [BUILT_IN, ...layers].reduce((below, layer) => extend(below, layer, declare), EMPTY);
  table = extend(table, projectUse, configure);
  return suiteUses.reduce((below, uses) => extend(below, uses, declare), table);
}

/** Options that are the same for all tests of a worker, in Playwright. */
const WORKER_OPTIONS = ['browserName', 'channel', 'connectOptions', 'defaultBrowserType', 'headless', 'launchOptions', 'screenshot', 'trace', 'video'];

/** Whether all of these are the same for all tests of a worker. */
export const areShared = (table, names) => names.every((name) => table.get(name)?.scope === 'worker' || (table.has(name) && WORKER_OPTIONS.includes(name)));

const given = (table, names) => Object.fromEntries(names.map((name) => [name, table.get(name).value]).filter(([, value]) => typeof value !== 'function'));

/** The options of a test that `playwright.request.newContext()` and `browser.newContext()` start from. */
export function defaultsOf(table) {
  return { requestDefaults: given(table, REQUEST_OPTIONS), contextDefaults: settingsOf(given(table, ['contextOptions', ...CONTEXT_OPTIONS])) };
}

/** The names a function destructures from its first parameter. */
export function parameterNames(fn) {
  const source = String(fn).replace(/\/\*[\s\S]*?\*\/|\/\/[^\n]*/g, '');
  const open = source.indexOf('(');
  const first = source.slice(open + 1).trimStart();
  if (!first.startsWith('{')) {
    if (first.startsWith(')') || /^_\w*\s*[,)]/.test(first)) return [];
    throw new Error(`the first argument must use object destructuring: ${source.split('\n')[0].slice(0, 80)}`);
  }
  const names = [];
  let depth = 0;
  let name = '';
  for (const character of first) {
    if ('{[('.includes(character)) depth++;
    if ('}])'.includes(character)) depth--;
    if (depth === 0 || (depth === 1 && character === ',')) {
      const [clean] = name.replace(/^\{/, '').split(/[:=]/);
      if (clean.trim()) names.push(clean.trim());
      name = '';
      if (depth === 0) break;
    } else name += character;
  }
  if (names.some((item) => item.startsWith('...'))) throw new Error('fixtures cannot be collected with a rest element');
  return names;
}

/** Live fixtures of one scope: a test's, a beforeAll or afterAll hook's, or a worker's. */
export class FixturePool {
  #live = new Map();
  #order = [];

  constructor(scope, parent) {
    this.scope = scope;
    this.parent = parent;
  }

  async values(names, table, info) {
    const values = {};
    for (const name of names) values[name] = await this.#get(this.#lookup(name, table), table, info);
    return values;
  }

  setUpAuto(table, info) {
    const names = [...table.values()].filter((item) => item.auto && (item.scope === 'worker' || this.scope !== 'worker')).map((item) => item.name);
    return this.values(names, table, info);
  }

  #lookup(name, table) {
    const found = table.get(name);
    if (!found) throw new Error(`unknown fixture "${name}"`);
    return found;
  }

  async #get(item, table, info) {
    if (item.scope === 'worker' && this.scope !== 'worker') return this.parent.#get(item, table, info);
    if (typeof item.value !== 'function') return item.value;
    const sources = this.scope === 'worker' ? this.#sources(item, table) : [];
    const existing = this.#live.get(item)?.find((live) => live.sources.every((source, index) => source === sources[index]));
    if (existing) return existing.value;
    if ((item.scope === 'test' && this.scope === 'worker') || (item.name === 'context' && this.scope === 'hook')) throw new Error(`the "${item.name}" fixture belongs to a test and cannot be used here`);

    const needs = {};
    // A fixture that asks for its own name gets the one it replaces.
    for (const name of item.needs) needs[name] = await this.#get(name === item.name ? item.previous : this.#lookup(name, table), table, info);

    const live = { sources };
    const released = new Promise((resolve) => (live.release = resolve));
    const setUp = () => new Promise((ready, failed) => {
      const use = (value) => {
        live.value = value;
        ready();
        return released;
      };
      live.finished = Promise.resolve(item.value(needs, use, info)).then(() => {
        if (!('value' in live)) throw new Error(`the "${item.name}" fixture never called use()`);
      });
      live.finished.catch(failed);
    });
    const own = item.timeout ?? (item.scope === 'worker' ? current.project?.timeout : undefined);
    await (own === undefined || !current.test ? setUp() : current.test.apart(item.name, own, setUp));
    this.#live.set(item, [...(this.#live.get(item) ?? []), live]);
    this.#order.push(live);
    return live.value;
  }

  /** What a fixture is made from. Files that set a worker option differently must not share the result. */
  #sources(item, table) {
    if (typeof item.value !== 'function') return [item.value];
    return [item, ...item.needs.flatMap((name) => this.#sources(name === item.name ? item.previous : this.#lookup(name, table), table))];
  }

  /** Tears everything down, newest first, and answers what went wrong. */
  async tearDown() {
    const errors = [];
    for (const live of this.#order.reverse()) {
      live.release();
      await live.finished.catch((error) => errors.push(error));
    }
    this.#order = [];
    this.#live.clear();
    return errors;
  }
}
