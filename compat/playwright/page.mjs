import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { apiCall, current, perform, strictApi, timeLeft } from './current.mjs';
import { Emitter } from './emitter.mjs';
import { isRead } from './journal.mjs';
import { Finders, Locator, parseSelector, pattern } from './locator.mjs';
import { Routes, Traffic, handleRoute } from './network.mjs';
import { APIRequestContext } from './request.mjs';
import { inPage, pack, unpack, untilInPage } from './values.mjs';

const PLUGIN = 'chromium';

/** Playwright's URL globs, regular expressions, and predicates as one test. */
export function urlMatcher(expected, baseURL) {
  if (typeof expected === 'function') return (url) => expected(new URL(url));
  if (expected instanceof RegExp) return (url) => new RegExp(expected.source, expected.flags.replace(/[gy]/g, '')).test(url);
  const regex = urlPattern(expected, baseURL);
  return typeof regex === 'string' ? (url) => url === regex : (url) => regex.test(url);
}

/** A plain URL stays a string; one with glob characters becomes a RegExp. */
export function urlPattern(expected, baseURL) {
  if (expected instanceof RegExp) return expected;
  if (!expected.includes('*') && !/\{.*\}/.test(expected)) return resolveUrl(expected, baseURL);
  const glob = expected.startsWith('*') || !baseURL ? expected : resolveUrl(expected, baseURL).replaceAll('%7B', '{').replaceAll('%7D', '}');
  const source = glob.replace(/\*\*\/|\*\*|\*|\{([^}]*)\}|[.+?^$()|[\]\\]/g, (token, choices) => {
    if (token === '**/') return '(?:.*/)?';
    if (token === '**') return '.*';
    if (token === '*') return '[^/]*';
    if (choices !== undefined) return `(?:${choices.split(',').join('|')})`;
    return `\\${token}`;
  });
  return new RegExp(`^${source}$`);
}

function resolveUrl(url, baseURL) {
  try {
    return new URL(url, baseURL).href;
  } catch {
    return url;
  }
}

class Keyboard {
  #page;
  constructor(page) {
    this.#page = page;
  }
  press(key, { delay = 0 } = {}) {
    return apiCall(`keyboard.press('${key}')`, async () => {
      if (!delay) return this.#page._call('press', { key });
      const keys = key.split(/(?<=[^+])\+/);
      for (const name of keys) await this.#page._call('key_down', { key: name });
      await sleep(delay);
      for (const name of keys.reverse()) await this.#page._call('key_up', { key: name });
    });
  }
  down(key) {
    return apiCall(`keyboard.down('${key}')`, () => this.#page._call('key_down', { key }));
  }
  up(key) {
    return apiCall(`keyboard.up('${key}')`, () => this.#page._call('key_up', { key }));
  }
  insertText(text) {
    return apiCall('keyboard.insertText()', () => this.#page._call('insert_text', { text }));
  }
  type(text, { delay = 0 } = {}) {
    return apiCall(`keyboard.type('${text}')`, async () => {
      for (const character of text) {
        if (character === '\n') await this.#page._call('press', { key: 'Enter' });
        else if (character === '\t') await this.#page._call('press', { key: 'Tab' });
        else await this.#page._call('press', { key: character });
        if (delay) await sleep(delay);
      }
    });
  }
}

class Mouse {
  #page;
  constructor(page) {
    this.#page = page;
  }
  move(x, y, { steps = 1 } = {}) {
    return apiCall(`mouse.move(${x}, ${y})`, () => this.#page._call('mouse_move', { x, y, steps }));
  }
  down({ button, clickCount: count } = {}) {
    return apiCall('mouse.down()', () => this.#page._call('mouse_down', { button, count }));
  }
  up({ button, clickCount: count } = {}) {
    return apiCall('mouse.up()', () => this.#page._call('mouse_up', { button, count }));
  }
  click(x, y, { button, clickCount = 1, delay = 0 } = {}) {
    return apiCall(`mouse.${clickCount === 2 ? 'dblclick' : 'click'}(${x}, ${y})`, async () => {
      await this.#page._call('mouse_move', { x, y });
      for (let count = 1; count <= clickCount; count++) {
        await this.#page._call('mouse_down', { button, count });
        if (delay) await sleep(delay);
        await this.#page._call('mouse_up', { button, count });
      }
    });
  }
  dblclick(x, y, options) {
    return this.click(x, y, { ...options, clickCount: 2 });
  }
  wheel(x, y) {
    return apiCall(`mouse.wheel(${x}, ${y})`, () => this.#page._call('wheel', { x, y }));
  }
}

/** What has to be watched for an event to be told. */
const TOPICS = {
  request: 'network', response: 'network', requestfinished: 'network', requestfailed: 'network', console: 'console', pageerror: 'console',
  dialog: 'dialog', close: null,
};
function topicOf(name, event) {
  if (!(event in TOPICS)) throw new Error(`the event "${event}" of a ${name} is not supported by EveryTest yet`);
  return TOPICS[event];
}

class ConsoleMessage {
  #raw;
  #page;
  constructor(page, raw) {
    this.#page = page;
    this.#raw = raw;
    return strictApi(this, 'consoleMessage');
  }
  type() {
    return this.#raw.type;
  }
  text() {
    return this.#raw.args.map(({ type, value, unserializableValue, description }) => (type === 'string' ? value : unserializableValue ?? description ?? String(value))).join(' ');
  }
  page() {
    return this.#page;
  }
  location() {
    const { url = '', lineNumber = 0, columnNumber = 0 } = this.#raw.stackTrace?.callFrames[0] ?? {};
    return { url, lineNumber, columnNumber };
  }
}

class Dialog {
  #raw;
  #page;
  #answer;
  constructor(page, raw, answer) {
    this.#page = page;
    this.#raw = raw;
    this.#answer = answer;
    return strictApi(this, 'dialog');
  }
  type() {
    return this.#raw.type;
  }
  message() {
    return this.#raw.message;
  }
  defaultValue() {
    return this.#raw.defaultPrompt ?? '';
  }
  page() {
    return this.#page;
  }
  accept(text) {
    return this.#answer(true, text);
  }
  dismiss() {
    return this.#answer(false);
  }
}

function thrownError({ exceptionDetails: { exception, text } }) {
  const description = exception?.description ?? (exception && 'value' in exception ? String(exception.value) : text);
  const [, name, message] = /^(\w*Error): ([^]*?)(?=\n\s+at |$)/.exec(description) ?? [null, 'Error', description];
  return Object.assign(new Error(message), { name, stack: description });
}

export class Page extends Emitter(Finders(Object)) {
  _name = 'page';
  #topics = new Set();
  /** Watching has begun once this settles; what the test does next waits for it. */
  #preparing;
  #traffic;
  #routes = new Routes();
  #api;
  #context;
  #id;
  #closed = false;

  constructor(context, id) {
    super();
    this.#context = context;
    this.#id = id;
    this._id = id;
    this._defaults = { action: context.options.actionTimeout, navigation: context.options.navigationTimeout };
    this.keyboard = strictApi(new Keyboard(this), 'keyboard');
    this.mouse = strictApi(new Mouse(this), 'mouse');
    this.#traffic = new Traffic(this, (event, value) => this._tell(event, value));
    this.#api = strictApi(this, 'page');
    return this.#api;
  }

  /** Straight to the plugin: these belong to no step of the test. */
  #ask(action, params) {
    return this.#context._ask(action, { ...params, page: this.#id });
  }
  #prepare(asked) {
    this.#preparing = Promise.all([this.#preparing, asked]);
    this.#preparing.catch(() => {});
    return this.#preparing;
  }
  _expect(event) {
    const topic = topicOf('page', event);
    if (!topic || this.#topics.has(topic)) return;
    this.#topics.add(topic);
    this.#prepare(this.#ask('watch', { topic }));
  }
  _tell(event, value) {
    const heard = this._emit(event, value);
    return this.#context._emit(event, value) || heard;
  }
  /** What the plugin tells about this page. */
  _hear(event, data) {
    if (event === 'route') {
      const decide = (id, decision) => this.#ask('decide_request', { id, decision });
      return handleRoute(this, data, decide, [this.#routes, this.#context._routes]);
    }
    if (event === 'console') return this._tell('console', new ConsoleMessage(this.#api, data));
    if (event === 'exception') return this._tell('pageerror', thrownError(data));
    if (event !== 'dialog') return this.#traffic.hear(event, data);
    const dialog = new Dialog(this.#api, data, (accept, text) => this.#ask('answer_dialog', { accept, text }));
    return this._tell('dialog', dialog) || dialog.dismiss();
  }

  _holdRequests() {
    if (current.journal) current.journal.cannotRepeat = true;
    return this.#prepare(this.#ask('hold_requests', { patterns: [...this.#routes.patterns, ...this.#context._routes.patterns] }));
  }
  route(url, handler, options) {
    this.#routes.add(url, urlMatcher(url, this.#context.options.baseURL), handler, options);
    return apiCall(`page.route('${url}')`, () => this._holdRequests());
  }
  unroute(url, handler) {
    this.#routes.remove(url, handler);
    return apiCall(`page.unroute('${url}')`, () => this._holdRequests());
  }
  unrouteAll() {
    this.#routes.clear();
    return apiCall('page.unrouteAll()', () => this._holdRequests());
  }
  waitForRequest(wanted, { timeout = this._defaults.action } = {}) {
    return this.#waitForTraffic('waitForRequest', 'request', wanted, timeout);
  }
  waitForResponse(wanted, { timeout = this._defaults.action } = {}) {
    return this.#waitForTraffic('waitForResponse', 'response', wanted, timeout);
  }
  #waitForTraffic(name, event, wanted, timeout) {
    const isFunction = typeof wanted === 'function';
    const matches = isFunction ? wanted : ((matcher) => (item) => matcher(item.url()))(urlMatcher(wanted, this.#context.options.baseURL));
    const shown = isFunction ? '' : wanted instanceof RegExp ? wanted : `'${wanted}'`;
    return this._wait(`${name}(${shown})`, event, matches, timeout, `matching ${event}`);
  }

  _find(parts, title) {
    return new Locator(this, parts, title);
  }
  async _call(action, params, timeout) {
    const { test } = current;
    if (this.#preparing) await this.#preparing;
    if (test) test.lastCall = { page: this, target: undefined };
    return this.#context._request('call', action, { ...params, page: this.#id, timeout: timeLeft(timeout) }).catch((error) => {
      if (test) test.lastCall = { page: this, target: params?.target };
      throw error;
    });
  }
  /** What the page shows, for the report of a failure. */
  _look(target) {
    return this.#context._look({ target, page: this.#id });
  }

  context() {
    return this.#context;
  }
  /** Shares its cookies with the pages of the context. */
  get request() {
    return this.#context.request;
  }
  isClosed() {
    return this.#closed;
  }
  setDefaultTimeout(timeout) {
    this._defaults = { action: timeout, navigation: timeout };
  }
  setDefaultNavigationTimeout(timeout) {
    this._defaults.navigation = timeout;
  }

  goto(url, { waitUntil, timeout = this._defaults.navigation } = {}) {
    const address = resolveUrl(url, this.#context.options.baseURL);
    return apiCall(`page.goto('${url}')`, async () => {
      await this._call('goto', { url: address, until: waitUntil }, timeout);
      return null;
    });
  }
  reload({ waitUntil, timeout = this._defaults.navigation } = {}) {
    return apiCall('page.reload()', () => this._call('reload', { until: waitUntil }, timeout));
  }
  goBack({ timeout = this._defaults.navigation } = {}) {
    return apiCall('page.goBack()', () => this._call('traverse', { delta: -1 }, timeout));
  }
  goForward({ timeout = this._defaults.navigation } = {}) {
    return apiCall('page.goForward()', () => this._call('traverse', { delta: 1 }, timeout));
  }
  waitForLoadState(until = 'load', { timeout = this._defaults.navigation } = {}) {
    return apiCall(`page.waitForLoadState('${until}')`, () => this._call('wait_for_load', { until }, timeout));
  }
  waitForURL(url, { waitUntil = 'load', timeout = this._defaults.navigation } = {}) {
    if (typeof url === 'function') throw new Error('page.waitForURL() with a function is not supported by EveryTest yet');
    const expected = pattern(urlPattern(url, this.#context.options.baseURL));
    return apiCall(`page.waitForURL('${url}')`, async () => {
      await this._call('expect', { matcher: 'toHaveURL', expected, not: false }, timeout);
      if (waitUntil !== 'commit') await this._call('wait_for_load', { until: waitUntil }, timeout);
    });
  }
  waitForTimeout(ms) {
    return apiCall(`page.waitForTimeout(${ms})`, () => perform(`wait ${ms}`, {}, () => sleep(ms)));
  }
  dragAndDrop(source, target, { strict, ...options } = {}) {
    const [from, to] = [source, target].map((selector) => (strict ? this.locator(selector) : this.locator(selector).first()));
    return from.dragTo(to, options);
  }
  waitForSelector(selector, options) {
    return this.locator(selector).first().waitFor(options);
  }

  /** The address as of the last call; it is read without a round trip, as in Playwright. */
  url() {
    return this.#context._urls.get(this.#id) ?? 'about:blank';
  }
  title() {
    return apiCall('page.title()', () => this._call('title', {}));
  }
  content() {
    return apiCall('page.content()', () => this._call('content', {}));
  }
  async evaluate(fn, argument) {
    return unpack(await apiCall('page.evaluate()', () => this._call('evaluate', { function: inPage(fn), argument: pack(argument) })));
  }
  $eval(selector, fn, argument) {
    return this.locator(selector).first().evaluate(fn, argument);
  }
  $$eval(selector, fn, argument) {
    return this.locator(selector).evaluateAll(fn, argument);
  }
  async waitForFunction(fn, argument, { timeout = this._defaults.action, polling } = {}) {
    const asked = { function: untilInPage(fn, polling), argument: pack(argument) };
    const value = unpack(await apiCall('page.waitForFunction()', () => this._call('wait_for_function', asked, timeout)));
    return strictApi({ jsonValue: async () => value, dispose: async () => {}, toString: () => String(value) }, 'jsHandle');
  }
  async addInitScript(script, argument) {
    const source = await initScript(script, argument);
    return apiCall('page.addInitScript()', () => this._call('add_init_script', { source }));
  }
  addStyleTag(tag) {
    return this.#addTag('addStyleTag', 'style', tag);
  }
  addScriptTag(tag) {
    return this.#addTag('addScriptTag', 'script', tag);
  }
  async #addTag(name, kind, { url, path, content, type }) {
    const text = path ? await readFile(path, 'utf8') : content;
    const asked = { function: inPage(insertTag), argument: pack({ kind, url, text, type }) };
    await apiCall(`page.${name}()`, () => this._call('evaluate', asked));
  }
  setViewportSize(size) {
    return apiCall('page.setViewportSize()', () => this._call('set_viewport', size));
  }
  async screenshot({ path, fullPage = false } = {}) {
    const { data } = await apiCall('page.screenshot()', () => this._call('screenshot', { fullPage }));
    const image = Buffer.from(data, 'base64');
    if (path) {
      await mkdir(dirname(path), { recursive: true });
      await writeFile(path, image);
    }
    return image;
  }
  async close() {
    if (this.#closed) return;
    await this._call('close_page', {});
    this.#closed = true;
    this._tell('close', this.#api);
  }
}

// The older style, where the page takes the selector itself.
const DELEGATED = [
  'blur', 'check', 'click', 'dblclick', 'dispatchEvent', 'fill', 'focus', 'getAttribute', 'hover', 'innerHTML', 'innerText', 'inputValue', 'isChecked',
  'isDisabled', 'isEditable', 'isEnabled', 'isHidden', 'isVisible', 'press', 'selectOption', 'setChecked', 'textContent', 'type', 'uncheck',
];
for (const name of DELEGATED) {
  Page.prototype[name] = function (selector, ...args) {
    parseSelector(selector);
    const locator = this.locator(selector);
    return (args.at(-1)?.strict ? locator : locator.first())[name](...args);
  };
}

async function initScript(script, argument) {
  if (typeof script === 'function') return `(${inPage(script)})(${JSON.stringify(pack(argument))})`;
  if (typeof script === 'string') return script;
  return script.path ? readFile(script.path, 'utf8') : script.content;
}

// These run in the page.
const insertTag = ({ kind, url, text, type }) =>
  new Promise((resolve, reject) => {
    const tag = document.createElement(kind === 'style' && url ? 'link' : kind);
    if (url) Object.assign(tag, kind === 'style' ? { rel: 'stylesheet', href: url } : { src: url });
    else tag.append(text);
    if (type) tag.type = type;
    tag.onload = () => resolve();
    tag.onerror = () => reject(new Error(`could not load ${url ?? 'it'}`));
    document.head.append(tag);
    if (!url) resolve();
  });
const readStorage = () => [{ ...localStorage }, { ...sessionStorage }];
const writeStorage = (stored) => {
  for (const [index, storage] of [localStorage, sessionStorage].entries()) {
    storage.clear();
    for (const [name, value] of Object.entries(stored[index])) storage.setItem(name, value);
  }
};

const CONTEXT_OPTIONS = ['isolate', 'viewport', 'deviceScaleFactor', 'isMobile', 'userAgent'];
/** Options that change what a page sees. Ignoring one would test something else. */
const UNSUPPORTED = [
  'acceptDownloads', 'bypassCSP', 'clientCertificates', 'colorScheme', 'extraHTTPHeaders', 'geolocation', 'httpCredentials',
  'ignoreHTTPSErrors', 'locale', 'offline', 'permissions', 'proxy', 'storageState', 'timezoneId',
];

export class BrowserContext extends Emitter(Object) {
  _name = 'context';
  _routes = new Routes();
  #topicEvents = new Set();
  #session;
  #first = true;
  #pages = [];
  #request;
  #initScripts = [];
  /** Kept by session: a test that is replayed makes this object again, but not the session. */
  static #urls = new Map();
  errors = [];

  static async open(options) {
    const unsupported = UNSUPPORTED.filter((name) => options[name] !== undefined && options[name] !== null);
    if (unsupported.length) throw new Error(`the option "${unsupported.join('", "')}" is not supported by EveryTest yet`);
    const config = Object.fromEntries(CONTEXT_OPTIONS.filter((name) => options[name] != null).map((name) => [name, options[name]]));
    const open = () => current.connection.request(PLUGIN, 'open', { params: config });
    const session = await perform(JSON.stringify(['open', config]), {}, open);
    return new BrowserContext(session, options);
  }

  constructor(session, options) {
    super();
    this.#session = session;
    this.options = options;
    this._defaults = { action: options.actionTimeout };
    if (!BrowserContext.#urls.has(session)) BrowserContext.#urls.set(session, new Map());
    this._urls = BrowserContext.#urls.get(session);
    current.connection.listen(PLUGIN, session, (event, data) => {
      if (event === 'page_error') this.errors.push(data);
      else if (event === 'url') {
        this._urls.set(data.page, data.url);
        current.journal?.loaded();
      } else this.#pages.find((page) => page._id === data.page)?._hear(event, data.data);
    });
    return strictApi(this, 'context');
  }

  _request(method, action, params) {
    const send = () => current.connection.request(PLUGIN, method, { session: this.#session, action, params });
    if (!current.journal) return send();
    const { timeout, page: id = 0, ...asked } = params ?? {};
    const call = (name, input) =>
      current.connection.request(PLUGIN, 'call', { session: this.#session, action: name, params: { ...input, page: id, timeout: timeLeft() } });
    const page = {
      session: this.#session, id,
      url: () => this._urls.get(id),
      restore: (url) => this._urls.set(id, url),
      stored: () => call('evaluate', { function: String(readStorage) }).catch(() => null),
      reload: async (stored) => {
        if (stored) await call('evaluate', { function: String(writeStorage), argument: stored });
        await call('reload');
      },
    };
    return perform(JSON.stringify([this.#session, id, action, asked]), { read: isRead(action), page }, send);
  }
  _look(params) {
    return this._ask('look', { ...params, timeout: 1000 });
  }
  /** Asks the plugin for something that is no step of the test. */
  _ask(action, params) {
    return current.connection.request(PLUGIN, 'call', { session: this.#session, action, params: { timeout: timeLeft(), ...params } });
  }
  _expect(event) {
    topicOf('context', event);
    this.#topicEvents.add(event);
    for (const page of this.pages()) page._expect(event);
  }
  route(url, handler, options) {
    this._routes.add(url, urlMatcher(url, this.options.baseURL), handler, options);
    return apiCall(`context.route('${url}')`, () => this.#holdRequests());
  }
  unroute(url, handler) {
    this._routes.remove(url, handler);
    return apiCall(`context.unroute('${url}')`, () => this.#holdRequests());
  }
  unrouteAll() {
    this._routes.clear();
    return apiCall('context.unrouteAll()', () => this.#holdRequests());
  }
  #holdRequests() {
    return Promise.all(this.pages().map((page) => page._holdRequests()));
  }
  get request() {
    this.#request ??= new APIRequestContext(this.options, {
      read: () => this._request('call', 'cookies', {}),
      // A browser drops a cookie it does not accept without a word.
      write: (cookie) => this._request('call', 'add_cookie', { cookie }).catch(() => {}),
    });
    return this.#request;
  }
  async addInitScript(script, argument) {
    const source = await initScript(script, argument);
    this.#initScripts.push(source);
    await apiCall('context.addInitScript()', () => Promise.all(this.pages().map((page) => page._call('add_init_script', { source }))));
  }
  pages() {
    return this.#pages.filter((page) => !page.isClosed());
  }
  async newPage() {
    // Every session comes with its first tab.
    const id = this.#first ? 0 : await this._request('call', 'new_page', {});
    this.#first = false;
    const page = new Page(this, id);
    for (const source of this.#initScripts) await page._call('add_init_script', { source });
    this.#pages.push(page);
    for (const event of this.#topicEvents) page._expect(event);
    if (this._routes.patterns.length) await page._holdRequests();
    return page;
  }
  async close() {
    current.connection.unlisten(PLUGIN, this.#session);
    BrowserContext.#urls.delete(this.#session);
    const close = () => current.connection.request(PLUGIN, 'close', { session: this.#session });
    await perform(JSON.stringify(['close', this.#session]), {}, close);
  }
}

export class Browser {
  #defaults;
  constructor(defaults) {
    this.#defaults = defaults;
    return strictApi(this, 'browser');
  }
  newContext(options) {
    return BrowserContext.open({ ...this.#defaults, ...options });
  }
  async newPage(options) {
    return (await this.newContext(options)).newPage();
  }
}
