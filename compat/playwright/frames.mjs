// The documents of a page: the main one and those in its frames.
import { readFile } from 'node:fs/promises';
import { setTimeout as sleep } from 'node:timers/promises';
import { apiCall, current, now, perform, strictApi, timeLeft } from './current.mjs';
import { EngineError } from './connection.mjs';
import { hold, pageCall, waitAndHold } from './handles.mjs';
import { Finders, Locator, join, parseSelector, pattern } from './locator.mjs';
import { urlMatcher, urlPattern } from './page.mjs';
import { unpack } from './values.mjs';

const DELEGATED = [
  'blur', 'check', 'click', 'dblclick', 'dispatchEvent', 'fill', 'focus', 'getAttribute', 'hover', 'innerHTML', 'innerText', 'inputValue', 'isChecked',
  'isDisabled', 'isEditable', 'isEnabled', 'isHidden', 'isVisible', 'press', 'selectOption', 'setChecked', 'setInputFiles', 'tap', 'textContent', 'type', 'uncheck',
];

/** What pages and frames have in common. `_within` tells the plugin which document of `_host`, a page, is meant. */
export const Documents = (Base) =>
  class extends Base {
    get _host() {
      return this;
    }
    get _within() {
      return {};
    }
    #step(name, action, params, timeout) {
      return apiCall(`${this._name}.${name}`, () => this.#ask(action, params, timeout));
    }
    #ask(action, params, timeout) {
      return this._host._call(action, { ...params, ...this._within }, timeout);
    }

    async goto(url, { waitUntil, referer, timeout = this._defaults.navigation } = {}) {
      const params = { ...this._host._way(url, referer), until: waitUntil, ...this._within };
      return this._host._navigate(`${this._name}.goto('${url}')`, 'goto', params, timeout, this._frameId);
    }
    waitForLoadState(until = 'load', { timeout = this._defaults.navigation } = {}) {
      return this.#step(`waitForLoadState('${until}')`, 'wait_for_load', { until }, timeout);
    }
    waitForURL(url, { waitUntil = 'load', timeout = this._defaults.navigation } = {}) {
      const load = async () => {
        if (waitUntil !== 'commit') await this.#ask('wait_for_load', { until: waitUntil }, timeout);
      };
      if (typeof url === 'function') {
        const title = `${this._name}.waitForURL()`;
        return apiCall(title, async () => {
          await perform(title, {}, () => this.#untilURL(urlMatcher(url), timeout));
          await load();
        });
      }
      const expected = pattern(urlPattern(url, this._host._baseURL));
      return apiCall(`${this._name}.waitForURL('${url}')`, async () => {
        await this.#ask('expect', { matcher: 'toHaveURL', expected, not: false }, timeout);
        await load();
      });
    }
    async #untilURL(matches, timeout) {
      const left = timeLeft(timeout);
      for (const end = now() + left; !matches(this.url()); await sleep(20)) {
        if (now() >= end) throw new EngineError({ code: 'timeout', message: `no matching address within ${left}ms, it is ${this.url()}` });
      }
    }
    title() {
      return this.#step('title()', 'title', {});
    }
    content() {
      return this.#step('content()', 'content', {});
    }
    setContent(html, { waitUntil = 'load', timeout = this._defaults.navigation } = {}) {
      return apiCall(`${this._name}.setContent()`, async () => {
        await this.#ask('evaluate', pageCall(replaceContent, 'argument', html), timeout);
        if (waitUntil !== 'commit') await this.#ask('wait_for_load', { until: waitUntil }, timeout);
      });
    }
    addStyleTag(tag) {
      return this.#addTag('addStyleTag', 'style', tag);
    }
    addScriptTag(tag) {
      return this.#addTag('addScriptTag', 'script', tag);
    }
    async #addTag(name, kind, { url, path, content, type }) {
      const text = path ? await readFile(path, 'utf8') : content;
      const asked = pageCall(insertTag, 'argument', { kind, url, text, type }, { keep: true });
      return hold(this._host, await this.#step(`${name}()`, 'evaluate', asked));
    }

    async evaluate(fn, argument) {
      return unpack(await this.#step('evaluate()', 'evaluate', pageCall(fn, 'argument', argument)));
    }
    async evaluateHandle(fn, argument) {
      return hold(this._host, await this.#step('evaluateHandle()', 'evaluate', pageCall(fn, 'argument', argument, { keep: true })));
    }
    async waitForFunction(fn, argument, { timeout = this._defaults.action, polling } = {}) {
      const asked = pageCall(fn, 'argument', argument, { keep: true, polling: { every: polling } });
      return hold(this._host, await this.#step('waitForFunction()', 'wait_for_function', asked, timeout));
    }
    waitForSelector(selector, options) {
      return waitAndHold(this.locator(selector), options);
    }
    $(selector) {
      return this.locator(selector)._hold();
    }
    $$(selector) {
      return this.locator(selector).elementHandles();
    }
    $eval(selector, fn, argument) {
      return this.locator(selector).first().evaluate(fn, argument);
    }
    $$eval(selector, fn, argument) {
      return this.locator(selector).evaluateAll(fn, argument);
    }
    dragAndDrop(source, target, { strict, ...options } = {}) {
      const [from, to] = [source, target].map((selector) => (strict ? this.locator(selector) : this.locator(selector).first()));
      return from.dragTo(to, options);
    }
    static {
      // The older style, where the page takes the selector itself.
      for (const name of DELEGATED) {
        this.prototype[name] = function (selector, ...args) {
          parseSelector(selector);
          const locator = this.locator(selector);
          return (args.at(-1)?.strict ? locator : locator.first())[name](...args);
        };
      }
    }
  };

/** One document of a page. */
export class Frame extends Documents(Finders(Object)) {
  #id;
  /** `id` is nothing for the main one. */
  constructor(page, id) {
    super();
    this._page = page;
    this.#id = id;
    this._name = id ? 'frame' : 'page';
    // The browser gives a frame a new number every time, which nobody could recognize later.
    this._api = strictApi(this, 'frame', () => id && current.journal && (current.journal.cannotRepeat = true));
  }
  get _host() {
    return this._page;
  }
  get _defaults() {
    return this._page._defaults;
  }
  get _frameId() {
    return this.#id;
  }
  get _prefix() {
    return this.#id ? [{ kind: 'frame', id: this.#id }] : [];
  }
  get _within() {
    return this.#id ? { within: this._prefix } : {};
  }
  _find(parts, title) {
    return new Locator(this._page, join(this._prefix, parts), this.#id ? `frame.${title}` : title);
  }
  get #told() {
    return this._page._known.get(this.#id);
  }

  page() {
    return this._page._api;
  }
  url() {
    return this.#id ? (this.#told?.url ?? '') : this._page.url();
  }
  name() {
    return this.#told?.name ?? '';
  }
  isDetached() {
    return Boolean(this.#id && !this.#told);
  }
  parentFrame() {
    return this.#id ? this._page._frame(this.#told?.parent) : null;
  }
  childFrames() {
    const inside = [...this._page._known].filter(([, { parent }]) => (parent ?? undefined) === this.#id);
    return inside.map(([id]) => this._page._frame(id));
  }
  async frameElement() {
    if (!this.#id) throw new Error('Frame has been detached.');
    return hold(this._page, await this._page._ask('frame_element', { frame: this.#id }));
  }
  waitForTimeout(ms) {
    return this._page.waitForTimeout(ms);
  }
}

// These run in the page.
const insertTag = ({ kind, url, text, type }) =>
  new Promise((resolve, reject) => {
    const tag = document.createElement(kind === 'style' && url ? 'link' : kind);
    if (url) Object.assign(tag, kind === 'style' ? { rel: 'stylesheet', href: url } : { src: url });
    else tag.append(text);
    if (type) tag.type = type;
    tag.onload = () => resolve(tag);
    tag.onerror = () => reject(new Error(`could not load ${url ?? 'it'}`));
    document.head.append(tag);
    if (!url) resolve(tag);
  });
const replaceContent = (html) => {
  window.stop();
  document.open();
  document.write(html);
  document.close();
};
