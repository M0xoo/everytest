import { access, mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, extname, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { apiCall, current, perform, refuse, strictApi, timeLeft } from './current.mjs';
import { Emitter } from './emitter.mjs';
import { isRead } from './journal.mjs';
import { loaded } from './loader.mjs';
import { Finders, isCharacter, Locator, parseSelector, pattern } from './locator.mjs';
import { Routes, Traffic, handleRoute } from './network.mjs';
import { APIRequestContext, isSentTo, readState, saveState } from './request.mjs';
import { inPage, pack, unpack, untilInPage } from './values.mjs';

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

const originOf = (url) => (URL.canParse(url) ? new URL(url).origin : null);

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
  /** Tells the engine what is typed next, and has it find out whether that is a password. */
  #types(method, title, text, goes_on = false) {
    const typing = { title: `keyboard.${method}('${title}')`, hidden: `keyboard.${method}('•••')`, text, goes_on };
    // What this cannot say stays out of what is kept of the run.
    return this.#page._call('types_secret', { typing }).catch(() => {});
  }
  press(key, { delay = 0 } = {}) {
    return apiCall(`keyboard.press('${key}')`, async () => {
      if (isCharacter(key)) await this.#types('press', key, key);
      if (!delay) return this.#page._call('press', { key });
      const keys = key.split(/(?<=[^+])\+/);
      for (const name of keys) await this.#page._call('key_down', { key: name });
      await sleep(delay);
      for (const name of keys.reverse()) await this.#page._call('key_up', { key: name });
    });
  }
  down(key) {
    return apiCall(`keyboard.down('${key}')`, async () => {
      if (isCharacter(key)) await this.#types('down', key, key);
      return this.#page._call('key_down', { key });
    });
  }
  up(key) {
    // By now the focus may be somewhere else, so nobody can say what this was typed into.
    const typing = isCharacter(key) ? { title: `keyboard.up('${key}')`, hidden: "keyboard.up('•••')", text: key } : undefined;
    return apiCall(`keyboard.up('${key}')`, () => this.#page._call('key_up', { key, typing }));
  }
  insertText(text) {
    return apiCall('keyboard.insertText()', async () => {
      await this.#types('insertText', text, text);
      return this.#page._call('insert_text', { text });
    });
  }
  type(text, { delay = 0 } = {}) {
    return apiCall(`keyboard.type('${text}')`, async () => {
      // A tab or a new line may go on to another field.
      const parts = String(text).split(/(?<=[\t\n])/);
      for (const [index, part] of parts.entries()) {
        await this.#types('type', text, part, index + 1 < parts.length);
        for (const character of part) {
          if (character === '\n') await this.#page._call('press', { key: 'Enter' });
          else if (character === '\t') await this.#page._call('press', { key: 'Tab' });
          else await this.#page._call('press', { key: character });
          if (delay) await sleep(delay);
        }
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
  dialog: 'dialog', filechooser: 'filechooser', close: null,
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

class FileChooser {
  #raw;
  #page;
  constructor(page, raw) {
    this.#page = page;
    this.#raw = raw;
    return strictApi(this, 'fileChooser');
  }
  page() {
    return this.#page._api;
  }
  isMultiple() {
    return this.#raw.mode === 'selectMultiple';
  }
  setFiles(files, { timeout } = {}) {
    return apiCall('fileChooser.setFiles()', () => this.#page._setFiles({ node: this.#raw.backendNodeId }, files, timeout));
  }
}

function thrownError({ exceptionDetails: { exception, text } }) {
  const description = exception?.description ?? (exception && 'value' in exception ? String(exception.value) : text);
  const [, name, message] = /^(\w*Error): ([^]*?)(?=\n\s+at |$)/.exec(description) ?? [null, 'Error', description];
  return Object.assign(new Error(message), { name, stack: description });
}

class Touchscreen {
  #page;
  constructor(page) {
    this.#page = page;
  }
  tap(x, y) {
    return apiCall(`touchscreen.tap(${x}, ${y})`, () => this.#page._call('tap_at', { x, y }));
  }
}

/** A connection that speaks the browser's own protocol. */
class CDPSession extends Emitter(Object) {
  #page;
  #id;
  #detached = false;
  constructor(page, id) {
    super();
    this.#page = page;
    this.#id = id;
    return strictApi(this, 'cdpSession');
  }
  _expect() {}
  #ask(title, action, params) {
    return apiCall(title, () => {
      if (this.#detached) throw new Error('the session is closed');
      return this.#page._call(action, { ...params, session: this.#id });
    });
  }
  send(method, params = {}) {
    return this.#ask(`cdpSession.send('${method}')`, 'cdp_send', { method, params });
  }
  async detach() {
    await this.#ask('cdpSession.detach()', 'cdp_detach', {});
    this.#detached = true;
  }
}

/** Events of a page that its context tells, too. */
const SHARED = ['console', 'dialog', 'request', 'requestfailed', 'requestfinished', 'response'];

export class Page extends Emitter(Finders(Object)) {
  _name = 'page';
  #topics = new Set();
  /** Watching has begun once this settles; what the test does next waits for it. */
  #preparing;
  #traffic;
  #routes = new Routes();
  #headers = {};
  #media = {};
  #viewport;
  #context;
  #id;
  #closed = false;
  #sessions = new Map();

  constructor(context, id) {
    super();
    this.#context = context;
    this.#id = id;
    this._id = id;
    this._defaults = { action: context.options.actionTimeout, navigation: context.options.navigationTimeout };
    this.keyboard = strictApi(new Keyboard(this), 'keyboard');
    this.mouse = strictApi(new Mouse(this), 'mouse');
    this.touchscreen = strictApi(new Touchscreen(this), 'touchscreen');
    this.#traffic = new Traffic(this, (event, value) => this._tell(event, value));
    this.#viewport = context.options.viewport ?? null;
    this._api = strictApi(this, 'page');
    return this._api;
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
    if (!SHARED.includes(event)) return this._emit(event, value);
    const told = event === 'console' ? [this, this.#context] : [this.#context, this];
    return told.map((one) => one._emit(event, value)).includes(true);
  }
  /** What the plugin tells about this page. */
  _hear(event, data) {
    if (event === 'route') {
      const decide = (id, decision) => this.#ask('decide_request', { id, decision });
      return handleRoute(this, data, decide, [this.#routes, this.#context._routes]);
    }
    if (event === 'cdp') return this.#sessions.get(data.session)?._emit(data.method, data.params);
    if (event === 'console') return this._tell('console', new ConsoleMessage(this._api, data));
    if (event === 'exception') return this._tell('pageerror', thrownError(data));
    if (event === 'file_chooser') return this._tell('filechooser', new FileChooser(this, data));
    if (['request', 'response', 'headers', 'request_ended'].includes(event)) return this.#traffic.hear(event, data);
    if (event !== 'dialog') return;
    const dialog = new Dialog(this._api, data, (accept, text) => this.#ask('answer_dialog', { accept, text }));
    return this._tell('dialog', dialog) || dialog.dismiss();
  }

  async _setFiles(where, files, timeout) {
    const list = [files].flat();
    const given = list.filter((file) => typeof file !== 'string');
    if (given.length && given.length < list.length) throw new Error('File paths cannot be mixed with buffers');
    if (list.length > 1) await this._call('evaluate', { ...where, function: inPage(expectMultiple, 'elements[0]'), argument: null }, timeout);
    if (list.length && !given.length) {
      const paths = list.map((path) => resolve(path));
      for (const path of paths) await access(path);
      return this._call('set_files', { ...where, paths }, timeout);
    }
    const payload = given.map(({ name, mimeType, buffer }) => ({ name, type: mimeType, content: Buffer.from(buffer).toString('base64') }));
    return this._call('evaluate', { ...where, function: inPage(chooseFiles, 'elements[0], argument'), argument: pack(payload) }, timeout);
  }

  setExtraHTTPHeaders(headers) {
    this.#headers = headers;
    return apiCall('page.setExtraHTTPHeaders()', () => this._sendHeaders());
  }
  _sendHeaders() {
    return this._call('set_headers', { headers: { ...this.#context._headers, ...this.#headers } });
  }
  /** Answers every request with an empty document, to reach what an origin stores without the site itself. */
  async _useOrigin(origin, fn, argument) {
    await this.#ask('hold_requests', { patterns: ['*'] });
    this.#routes.add('', () => true, (route) => route.fulfill({ contentType: 'text/html', body: '' }));
    await this._call('goto', { url: origin });
    const result = await this._call('evaluate', { function: inPage(fn), argument: pack(argument) });
    this.#routes.clear();
    await this.#ask('hold_requests', { patterns: [] });
    return unpack(result);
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
  async _call(action, params, timeout, around) {
    const { test } = current;
    if (this.#preparing) await this.#preparing;
    if (test) test.lastCall = { page: this, target: undefined };
    return this.#context._request('call', action, { ...params, page: this.#id, timeout: timeLeft(timeout) }, around).catch((error) => {
      if (test) test.lastCall = { page: this, target: params?.target };
      throw error;
    });
  }
  /** What the page shows, for the report of a failure. */
  _look(target) {
    return this.#context._look({ target, page: this.#id });
  }

  context() {
    return this.#context._api;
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

  async goto(url, { waitUntil, referer, timeout = this._defaults.navigation } = {}) {
    const headers = Object.entries({ ...this.#context._headers, ...this.#headers });
    const header = headers.findLast(([name]) => name.toLowerCase() === 'referer')?.[1];
    if (referer !== undefined && header !== undefined && referer !== header) throw new Error('"referer" is already specified as extra HTTP header');
    const address = resolveUrl(url, this.#context.options.baseURL);
    return this.#navigate(`page.goto('${url}')`, 'goto', { url: address, referrer: referer ?? header, until: waitUntil }, timeout);
  }
  reload({ waitUntil, timeout = this._defaults.navigation } = {}) {
    return this.#navigate('page.reload()', 'reload', { until: waitUntil }, timeout);
  }
  goBack({ waitUntil, timeout = this._defaults.navigation } = {}) {
    return this.#navigate('page.goBack()', 'traverse', { delta: -1, until: waitUntil }, timeout);
  }
  goForward({ waitUntil, timeout = this._defaults.navigation } = {}) {
    return this.#navigate('page.goForward()', 'traverse', { delta: 1, until: waitUntil }, timeout);
  }
  /** Answers with the response that brought the document, or null if nothing was asked of a server. */
  #navigate(title, action, params, timeout) {
    return apiCall(title, () => {
      this._expect('response');
      return this._call(action, params, timeout, async (navigate) => {
        this.#traffic.forgetDocument();
        await navigate();
        return this.#traffic.document();
      });
    });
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
  async _openSession() {
    // What it changes in the browser is not part of the steps a later attempt remembers.
    if (current.journal) current.journal.cannotRepeat = true;
    const id = await apiCall('context.newCDPSession()', () => this._call('cdp_attach', { browser: false }));
    const session = new CDPSession(this, id);
    this.#sessions.set(id, session);
    return session;
  }
  bringToFront() {
    return apiCall('page.bringToFront()', () => this._call('bring_to_front', {}));
  }
  /** Nobody is there to go on by hand. */
  async pause() {}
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
  setContent(html, { waitUntil = 'load', timeout = this._defaults.navigation } = {}) {
    const replace = (text) => {
      window.stop();
      document.open();
      document.write(text);
      document.close();
    };
    return apiCall('page.setContent()', async () => {
      await this._call('evaluate', { function: inPage(replace), argument: pack(html) }, timeout);
      if (waitUntil !== 'commit') await this._call('wait_for_load', { until: waitUntil }, timeout);
    });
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
  emulateMedia(options = {}) {
    // Only what is mentioned changes.
    Object.assign(this.#media, options);
    return apiCall('page.emulateMedia()', () => this._call('emulate', { settings: { media: mediaFrom({ ...this.#context.options, ...this.#media }) } }));
  }
  viewportSize() {
    return this.#viewport;
  }
  setViewportSize(size) {
    this.#viewport = { ...size };
    return apiCall('page.setViewportSize()', () => this._call('set_viewport', size));
  }
  screenshot(options) {
    return this._picture('page.screenshot()', options);
  }
  async _picture(title, { path, timeout = this._defaults.action, ...options } = {}, target) {
    const asked = await pictureFrom(options, path);
    const { data } = await apiCall(title, () => this._call('screenshot', { ...asked, target }, timeout));
    const image = Buffer.from(data, 'base64');
    if (path) {
      await mkdir(dirname(path), { recursive: true });
      await writeFile(path, image);
    }
    return image;
  }
  async close({ runBeforeUnload } = {}) {
    refuse('page.close()', { runBeforeUnload });
    if (this.#closed) return;
    await this._call('close_page', {});
    this._end();
  }
  _end() {
    this.#closed = true;
    this._tell('close', this._api);
  }
}

// The older style, where the page takes the selector itself.
const DELEGATED = [
  'blur', 'check', 'click', 'dblclick', 'dispatchEvent', 'fill', 'focus', 'getAttribute', 'hover', 'innerHTML', 'innerText', 'inputValue', 'isChecked',
  'isDisabled', 'isEditable', 'isEnabled', 'isHidden', 'isVisible', 'press', 'selectOption', 'setChecked', 'setInputFiles', 'tap', 'textContent', 'type', 'uncheck',
];
for (const name of DELEGATED) {
  Page.prototype[name] = function (selector, ...args) {
    parseSelector(selector);
    const locator = this.locator(selector);
    return (args.at(-1)?.strict ? locator : locator.first())[name](...args);
  };
}

/** What the plugin has to know to take a picture. */
async function pictureFrom({ type, scale, caret, animations, style = '', stylePath = [], mask = [], quality, fullPage, clip, omitBackground, maskColor, ...rest }, path) {
  refuse('screenshot()', rest);
  const styles = await Promise.all([stylePath].flat().map((file) => readFile(file, 'utf8')));
  const format = type ?? (path && extname(path).slice(1).replace(/^jpg$/, 'jpeg'));
  return {
    type: format || undefined, quality, fullPage, clip, omitBackground, maskColor,
    cssScale: scale === 'css', hidesCaret: caret !== 'initial', stopsAnimations: animations === 'disabled',
    style: style + styles.join('') || undefined, mask: mask.map(({ parts }) => parts),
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
const expectMultiple = (input) => {
  if (!input.multiple && !input.webkitdirectory) throw new Error('Non-multiple file input can only accept single file');
};
const chooseFiles = (input, files) => {
  if (input.nodeName !== 'INPUT' || input.type !== 'file') throw new Error('Node is not an HTMLInputElement of type file');
  const transfer = new DataTransfer();
  for (const { name, type, content } of files) transfer.items.add(new File([Uint8Array.from(atob(content), (c) => c.charCodeAt(0))], name, { type }));
  input.files = transfer.files;
  input.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
  input.dispatchEvent(new Event('change', { bubbles: true }));
};
const readLocal = () => Object.entries({ ...localStorage }).map(([name, value]) => ({ name, value }));
const writeLocal = (items) => {
  for (const { name, value } of items) localStorage.setItem(name, value);
};
const readStorage = () => [{ ...localStorage }, { ...sessionStorage }];
const writeStorage = (stored) => {
  for (const [index, storage] of [localStorage, sessionStorage].entries()) {
    storage.clear();
    for (const [name, value] of Object.entries(stored[index])) storage.setItem(name, value);
  }
};

/** Options the plugin takes as they are. */
const SETTINGS = [
  'viewport', 'deviceScaleFactor', 'isMobile', 'hasTouch', 'userAgent', 'locale', 'timezoneId', 'geolocation', 'permissions', 'bypassCSP',
  'ignoreHTTPSErrors', 'offline', 'serviceWorkers',
];
const MEDIA_FEATURES = {
  colorScheme: 'prefers-color-scheme', reducedMotion: 'prefers-reduced-motion', forcedColors: 'forced-colors', contrast: 'prefers-contrast',
};
function settingsFrom(options) {
  const settings = Object.fromEntries(SETTINGS.filter((name) => options[name] != null).map((name) => [name, options[name]]));
  if (options.javaScriptEnabled === false) settings.javaScriptDisabled = true;
  if (options.httpCredentials) {
    const { username, password, origin } = options.httpCredentials;
    settings.httpCredentials = { username, password, origin };
  }
  const media = mediaFrom(options);
  if (Object.keys(media.features).length) settings.media = media;
  return settings;
}
function mediaFrom({ media, ...options }) {
  const given = Object.entries(MEDIA_FEATURES).filter(([name]) => options[name] !== undefined);
  return { type: media ?? undefined, features: Object.fromEntries(given.map(([name, feature]) => [feature, options[name] && options[name] !== 'no-override' ? options[name] : ''])) };
}
/** Options that change what a page sees. Ignoring one would test something else. */
const UNSUPPORTED = [
  'clientCertificates', 'proxy',
];

export class BrowserContext extends Emitter(Object) {
  _name = 'context';
  _routes = new Routes();
  #topicEvents = new Set();
  /** The browser it is of, which is also the plugin that drives it. */
  #plugin;
  #session;
  #first = true;
  #pages = [];
  /** Stand for its service workers, whose requests are routed too. */
  #services = [];
  #closed = false;
  #request;
  #initScripts = [];
  /** Settings changed since it was opened. */
  #changes = [];
  #granted = new Map();
  /** Kept by session: a test that is replayed makes this object again, but not the session. */
  static #urls = new Map();
  /** By session too: the origins its pages have shown. */
  static #origins = new Map();
  errors = [];

  static async open(options) {
    const unsupported = UNSUPPORTED.filter((name) => options[name] !== undefined && options[name] !== null);
    if (unsupported.length) throw new Error(`the option "${unsupported.join('", "')}" is not supported by EveryTest yet`);
    const config = { isolate: options.isolate ?? true, settings: settingsFrom(options) };
    if ([...loaded.values()].some((source) => source.includes('networkidle'))) config.settings.followsRequests = true;
    const launch = launchFrom(options);
    if (launch) config.launch = launch;
    await start(options.browserName, launch);
    const open = () => current.connection.request(options.browserName, 'open', { params: config });
    const session = await perform(JSON.stringify(['open', config]), {}, open);
    const context = new BrowserContext(session, options);
    if (options.storageState) await context._restore(await readState(options.storageState));
    return context._api;
  }

  constructor(session, options) {
    super();
    this.#plugin = options.browserName;
    this.#session = session;
    this.options = options;
    this._defaults = { action: options.actionTimeout };
    this._headers = options.extraHTTPHeaders ?? {};
    const key = this.#key;
    if (!BrowserContext.#urls.has(key)) {
      BrowserContext.#urls.set(key, new Map());
      BrowserContext.#origins.set(key, new Set());
    }
    this._urls = BrowserContext.#urls.get(key);
    current.connection.listen(this.#plugin, session, (event, data) => {
      if (event === 'page_error') this.errors.push(data);
      else if (event === 'url') {
        this._urls.set(data.page, data.url);
        if (/^https?:/.test(data.url)) BrowserContext.#origins.get(key)?.add(new URL(data.url).origin);
        current.journal?.loaded();
      } else if (event === 'service_worker') this.#services.push(new Page(this, data.page));
      else [...this.#pages, ...this.#services].find((page) => page._id === data.page)?._hear(event, data.data);
    });
    this._api = strictApi(this, 'context');
    return this._api;
  }

  get #key() {
    return `${this.#plugin}:${this.#session}`;
  }

  /** `around` is given what sends the request, and its answer is the one that is kept. */
  _request(method, action, params, around = (send) => send()) {
    const send = () => around(() => current.connection.request(this.#plugin, method, { session: this.#session, action, params }));
    if (!current.journal) return send();
    const { timeout, page: id = 0, ...asked } = params ?? {};
    const call = (name, input) =>
      current.connection.request(this.#plugin, 'call', { session: this.#session, action: name, params: { ...input, page: id, timeout: timeLeft() } });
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
    return current.connection.request(this.#plugin, 'call', { session: this.#session, action, params: { timeout: timeLeft(), ...params } });
  }
  /** Changes for every page there is; ones opened later get them too. */
  async _emulate(title, settings) {
    this.#changes.push(settings);
    await apiCall(`context.${title}`, () => Promise.all(this.pages().map((page) => page._call('emulate', { settings }))));
  }
  grantPermissions(permissions, { origin } = {}) {
    const granted = this.#granted.get(origin) ?? new Set(origin ? [] : this.options.permissions);
    this.#granted.set(origin, new Set([...granted, ...permissions]));
    return this._emulate('grantPermissions()', { permissions: [...this.#granted.get(origin)], origin });
  }
  clearPermissions() {
    this.#granted.clear();
    this.options = { ...this.options, permissions: undefined };
    return this._emulate('clearPermissions()', { permissions: [] });
  }
  setGeolocation(geolocation) {
    return this._emulate('setGeolocation()', { geolocation });
  }
  setOffline(offline) {
    return this._emulate(`setOffline(${offline})`, { offline });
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
    const workers = this._ask('hold_worker_requests', { patterns: this._routes.patterns });
    return Promise.all([workers, ...this.pages().map((page) => page._holdRequests())]);
  }
  get request() {
    this.#request ??= new APIRequestContext(this.options, {
      read: () => this._request('call', 'cookies', {}),
      // A browser drops a cookie it does not accept without a word.
      write: (cookie) => this._request('call', 'add_cookie', { cookie }).catch(() => {}),
      storageState: (options) => this.storageState(options),
    });
    return this.#request;
  }
  async addInitScript(script, argument) {
    const source = await initScript(script, argument);
    this.#initScripts.push(source);
    await apiCall('context.addInitScript()', () => Promise.all(this.pages().map((page) => page._call('add_init_script', { source }))));
  }

  async cookies(urls = []) {
    const wanted = [urls].flat().map((url) => new URL(url));
    const all = await apiCall('context.cookies()', () => this._request('call', 'cookies', {}));
    return all.filter((cookie) => !wanted.length || wanted.some((url) => isSentTo(cookie, url))).map(({ name, value, domain, path, expires, httpOnly, secure, sameSite = 'Lax' }) => (
      { name, value, domain, path, expires, httpOnly, secure, sameSite }));
  }
  addCookies(cookies) {
    return apiCall('context.addCookies()', () => this.#addCookies(cookies));
  }
  async #addCookies(cookies) {
    for (const { url, ...cookie } of cookies) {
      if (!url && !(cookie.domain && cookie.path)) throw new Error('Cookie should have a url or a domain/path pair');
      const { hostname, pathname, protocol } = url ? new URL(url) : {};
      const placed = url ? { domain: hostname, path: pathname.slice(0, pathname.lastIndexOf('/') + 1), secure: protocol === 'https:' } : {};
      await this._request('call', 'add_cookie', { cookie: { ...placed, ...cookie } });
    }
  }
  clearCookies(only = {}) {
    const same = (wanted, value) => wanted === undefined || (wanted instanceof RegExp ? wanted.test(value) : wanted === value);
    return apiCall('context.clearCookies()', async () => {
      for (const { name, domain, path } of await this._request('call', 'cookies', {})) {
        if (!same(only.name, name) || !same(only.domain, domain) || !same(only.path, path)) continue;
        // One that expired long ago replaces it, and is gone.
        await this._request('call', 'add_cookie', { cookie: { name, value: '', domain, path, expires: 1 } });
      }
    });
  }
  async setExtraHTTPHeaders(headers) {
    this._headers = headers;
    await apiCall('context.setExtraHTTPHeaders()', () => Promise.all(this.pages().map((page) => page._sendHeaders())));
  }

  async storageState({ path, ...rest } = {}) {
    refuse('context.storageState()', rest);
    const origins = [];
    const cookies = await this.cookies();
    await apiCall('context.storageState()', async () => {
      const pages = new Map(this.pages().map((page) => [originOf(page.url()), page]));
      let extra;
      for (const origin of BrowserContext.#origins.get(this.#key)) {
        const page = pages.get(origin);
        if (!page) extra ??= await this.#open(await this._request('call', 'new_page', {}));
        const localStorage = page ? unpack(await page._call('evaluate', { function: inPage(readLocal), argument: null })) : await extra._useOrigin(origin, readLocal);
        if (localStorage.length) origins.push({ origin, localStorage });
      }
      if (extra) await this.#discard(extra);
    });
    return saveState({ cookies, origins }, path);
  }
  /** Starts from what an earlier context had stored. */
  async _restore({ cookies = [], origins = [] }) {
    await this.#addCookies(cookies);
    const filled = origins.filter(({ localStorage }) => localStorage?.length);
    if (!filled.length) return;
    // In the first tab, before the test gets it.
    const page = this.#open(0);
    for (const { origin, localStorage } of filled) await page._useOrigin(origin, writeLocal, localStorage);
    await page._call('goto', { url: 'about:blank' });
    await page._call('forget_history', {});
    this.#pages = [];
  }
  #open(id) {
    const page = new Page(this, id);
    this.#pages.push(page);
    return page;
  }
  async #discard(page) {
    await page._call('close_page', {});
    this.#pages = this.#pages.filter((other) => other !== page);
    this._urls.delete(page._id);
  }

  async newCDPSession(page) {
    if (!(page instanceof Page)) throw new Error('newCDPSession() for a frame is not supported by EveryTest yet');
    return page._openSession();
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
    for (const settings of this.#changes) await page._call('emulate', { settings });
    this.#pages.push(page);
    for (const event of this.#topicEvents) page._expect(event);
    if (Object.keys(this._headers).length) await page._sendHeaders();
    if (this._routes.patterns.length) await page._holdRequests();
    return page;
  }
  async close() {
    current.connection.unlisten(this.#plugin, this.#session);
    BrowserContext.#urls.delete(this.#key);
    BrowserContext.#origins.delete(this.#key);
    if (this.#closed) return;
    this.#closed = true;
    const pages = this.pages();
    const close = () => current.connection.request(this.#plugin, 'close', { session: this.#session });
    await perform(JSON.stringify(['close', this.#session]), {}, close);
    for (const page of pages) page._end();
  }
}

export class Browser {
  #defaults;
  constructor(defaults) {
    this.#defaults = defaults;
    return strictApi(this, 'browser');
  }
  newContext(options) {
    return BrowserContext.open({ ...this.#defaults, ...current.contextDefaults, ...options });
  }
  async newPage(options) {
    return (await this.newContext(options)).newPage();
  }
}

const started = new Set();

/** Waits until the browser runs. The test does not pay for that. */
async function start(browser, launch) {
  const params = { sessions: 0, at_once: 0, config: launch && { launch } };
  const key = JSON.stringify([browser, params]);
  if (!current.test || started.has(key)) return;
  started.add(key);
  // If it cannot start, opening a context says why.
  await current.test.apart('browser', 0, () => current.connection.request(browser, 'prepare', { params }).catch(() => {}));
}

/** Which browser the options ask for, as the plugin takes it. Nothing if it is the usual one. */
function launchFrom({ channel, headless, launchOptions = {} }) {
  const { args, env, executablePath: executable, ignoreDefaultArgs: ignored } = launchOptions;
  const launch = { channel: launchOptions.channel ?? channel, executable, env, ignored };
  if (args?.length) launch.args = args;
  if ((launchOptions.headless ?? headless) === false) launch.headed = true;
  const given = Object.entries(launch).filter(([, value]) => value !== undefined && value !== null);
  return given.length > 0 ? Object.fromEntries(given) : undefined;
}
