import { apiCall, strictApi, timeLeft, current } from './current.mjs';
import { hold, holdAll, pageCall } from './handles.mjs';
import { unpack } from './values.mjs';

export const pattern = (value) => (value instanceof RegExp ? { regex: value.source, flags: value.flags } : value);
const show = (value) => (value instanceof RegExp ? String(value) : typeof value === 'string' ? `'${value}'` : JSON.stringify(value));
/** Whether a key, or the last one of a chord, types a character. */
export const isCharacter = (key) => /^(?:.*\+)?.$/su.test(key);
const showOptions = (options) => {
  const entries = Object.entries(options ?? {}).filter(([, value]) => value !== undefined);
  return entries.length ? `{ ${entries.map(([key, value]) => `${key}: ${value?.parts ? value : show(value)}`).join(', ')} }` : '';
};
const call = (name, ...args) => `${name}(${args.filter((arg) => arg !== '').join(', ')})`;

const ENGINES = {
  css: (value) => ({ kind: 'css', value }),
  xpath: (value) => ({ kind: 'xpath', value }),
  text: (value) => {
    const regex = /^\/(.*)\/([a-z]*)$/.exec(value);
    if (regex) return { kind: 'text', value: { regex: regex[1], flags: regex[2] } };
    const quoted = /^(["'])(.*)\1$/.exec(value);
    return quoted ? { kind: 'text', value: quoted[2], exact: true } : { kind: 'text', value };
  },
  id: (value) => ({ kind: 'attribute', name: 'id', value, exact: true }),
  'data-testid': (value) => ({ kind: 'attribute', name: 'data-testid', value, exact: true }),
  nth: (value) => ({ kind: 'nth', index: Number(value) }),
  visible: (value) => ({ kind: 'filter', visible: value === 'true' }),
};

export function parseSelector(selector) {
  return selector.split(/\s*>>\s*/).flatMap((piece) => {
    if (/^(\/\/|\.\.|\(\/\/)/.test(piece)) return ENGINES.xpath(piece);
    const engine = /^([\w-]+)=(.*)$/s.exec(piece);
    if (!engine) return ENGINES.css(piece);
    if (!ENGINES[engine[1]]) throw new Error(`EveryTest does not support the selector engine "${engine[1]}" yet`);
    return ENGINES[engine[1]](engine[2]);
  });
}

const frameOf = (parts) => (parts[0]?.kind === 'frame' ? parts[0].id : undefined);
/** Goes on from `base` with `added`. Locators inside of `added` say which frame they belong to: it has to be the one of `base`. */
export function join(base, added) {
  const frame = frameOf(base);
  const inside = (parts) => {
    if (frameOf(parts) !== frame) throw new Error('Locators must belong to the same frame.');
    return frame === undefined ? parts : parts.slice(1);
  };
  const parts = added.flatMap(({ locator, ...part }) => {
    if (locator) return inside(locator);
    for (const name of ['has', 'hasNot', 'other']) if (part[name]) part[name] = inside(part[name]);
    return [part];
  });
  return [...base, ...parts];
}

/** The ways to find elements, shared by pages, frames and locators. */
const Finders = (Base) =>
  class extends Base {
    locator(selector, options) {
      if (typeof selector !== 'string') return this._find([{ locator: selector.parts }], `locator(${selector})`);
      const parts = [...parseSelector(selector), ...(options ? [filterPart(options)] : [])];
      return this._find(parts, call('locator', show(selector), showOptions(options)));
    }
    frameLocator(selector) {
      return new FrameLocator(this._find(parseSelector(selector), call('frameLocator', show(selector))));
    }
    getByRole(role, options = {}) {
      return this._find([{ kind: 'role', role, ...options, name: pattern(options.name) }], call('getByRole', show(role), showOptions(options)));
    }
    getByText(text, options) {
      return this._find([{ kind: 'text', value: pattern(text), exact: options?.exact }], call('getByText', show(text), showOptions(options)));
    }
    getByLabel(text, options) {
      return this._find([{ kind: 'label', value: pattern(text), exact: options?.exact }], call('getByLabel', show(text), showOptions(options)));
    }
    getByTestId(id) {
      const name = current.project?.use.testIdAttribute ?? 'data-testid';
      return this._find([{ kind: 'attribute', name, value: pattern(id), exact: true }], call('getByTestId', show(id)));
    }
    getByPlaceholder(text, options) {
      return this.#attribute('placeholder', 'getByPlaceholder', text, options);
    }
    getByAltText(text, options) {
      return this.#attribute('alt', 'getByAltText', text, options);
    }
    getByTitle(text, options) {
      return this.#attribute('title', 'getByTitle', text, options);
    }
    #attribute(name, method, text, options) {
      return this._find([{ kind: 'attribute', name, value: pattern(text), exact: options?.exact }], call(method, show(text), showOptions(options)));
    }
  };

const filterPart = ({ hasText, hasNotText, has, hasNot, visible }) => ({
  kind: 'filter', hasText: pattern(hasText), hasNotText: pattern(hasNotText), has: has?.parts, hasNot: hasNot?.parts, visible,
});

export class Locator extends Finders(Object) {
  constructor(page, parts, title) {
    super();
    Object.assign(this, { _page: page, parts, title });
    return strictApi(this, 'locator');
  }

  _find(parts, title) {
    return new Locator(this._page, join(this.parts, parts), `${this.title}.${title}`);
  }
  toString() {
    return this.title;
  }
  page() {
    return this._page;
  }

  filter(options = {}) {
    return this._find([filterPart(options)], call('filter', showOptions(options)));
  }
  nth(index) {
    return this._find([{ kind: 'nth', index }], `nth(${index})`);
  }
  first() {
    return this._find([{ kind: 'nth', index: 0 }], 'first()');
  }
  last() {
    return this._find([{ kind: 'nth', index: -1 }], 'last()');
  }
  and(other) {
    return this._find([{ kind: 'and', other: other.parts }], `and(${other})`);
  }
  or(other) {
    return this._find([{ kind: 'or', other: other.parts }], `or(${other})`);
  }
  contentFrame() {
    return new FrameLocator(new Locator(this._page, this.parts, `${this.title}.contentFrame()`));
  }
  async all() {
    return Array.from({ length: await this.count() }, (_, index) => this.nth(index));
  }

  #act(name, action, params = {}, options = {}, shown = '') {
    const { timeout = this._page._defaults.action, ...rest } = options;
    return apiCall(`${this.title}.${name}(${shown})`, () => this._page._call(action, { target: this.parts, ...rest, ...params }, timeout));
  }

  click(options = {}) {
    return this.#act('click', 'click', {}, options);
  }
  dblclick(options = {}) {
    return this.#act('dblclick', 'click', { clickCount: 2 }, options);
  }
  tap(options = {}) {
    return this.#act('tap', 'tap', {}, options);
  }
  hover(options = {}) {
    return this.#act('hover', 'hover', {}, options);
  }
  dragTo(target, { sourcePosition, targetPosition, ...options } = {}) {
    return this.#act('dragTo', 'drag', { to: target.parts, from_position: sourcePosition, to_position: targetPosition }, options, target);
  }
  scrollIntoViewIfNeeded(options) {
    return this.#act('scrollIntoViewIfNeeded', 'scroll_into_view', {}, options);
  }
  selectText(options) {
    return this.#act('selectText', 'select_text', {}, options);
  }
  dispatchEvent(type, init, options) {
    return this.#act('dispatchEvent', 'dispatch_event', { type, init }, options, show(type));
  }
  fill(text, options) {
    const typing = { title: `${this.title}.fill(${show(text)})`, hidden: `${this.title}.fill('•••')`, text: String(text) };
    return this.#act('fill', 'fill', { text: String(text), typing }, options, show(text));
  }
  clear(options) {
    return this.#act('clear', 'fill', { text: '' }, options);
  }
  press(key, options) {
    const typing = isCharacter(key) ? { title: `${this.title}.press(${show(key)})`, hidden: `${this.title}.press('•••')`, text: key } : undefined;
    return this.#act('press', 'press', { key, typing }, options, show(key));
  }
  async pressSequentially(text, { delay = 0, timeout } = {}) {
    await this.focus({ timeout });
    await this._page.keyboard.type(text, { delay });
  }
  type(text, options) {
    return this.pressSequentially(text, options);
  }
  focus(options) {
    return this.#act('focus', 'focus', {}, options);
  }
  blur(options) {
    return this.#act('blur', 'blur', {}, options);
  }
  check(options) {
    return this.setChecked(true, options);
  }
  uncheck(options) {
    return this.setChecked(false, options);
  }
  async setChecked(checked, options) {
    if ((await this.isChecked(options)) === checked) return;
    await this.click(options);
    if (options?.trial) return;
    if ((await this.isChecked(options)) !== checked) throw new Error(`${this.title}: clicking did not change whether it is checked`);
  }
  selectOption(values, options) {
    const list = [values].flat().filter((value) => value !== null);
    return this.#act('selectOption', 'select', { options: list }, options, show(values));
  }
  setInputFiles(files, { timeout = this._page._defaults.action } = {}) {
    return apiCall(`${this.title}.setInputFiles()`, () => this._page._setFiles({ target: this.parts, control: true }, files, timeout));
  }
  waitFor({ state = 'visible', timeout } = {}) {
    return this.#act('waitFor', 'wait_for', { state }, { timeout }, state);
  }

  async evaluate(fn, argument, options) {
    return unpack(await this.#act('evaluate', 'evaluate', pageCall(fn, 'elements[0], argument', argument), options));
  }
  async evaluateAll(fn, argument) {
    return unpack(await this.#act('evaluateAll', 'evaluate', { ...pageCall(fn, 'elements, argument', argument), all: true }));
  }
  async evaluateHandle(fn, argument, options) {
    const asked = pageCall(fn, 'elements[0], argument', argument, { keep: true });
    return hold(this._page, await this.#act('evaluateHandle', 'evaluate', asked, options));
  }
  async elementHandle(options) {
    const asked = pageCall('(element) => element', 'elements[0]', undefined, { keep: true });
    return hold(this._page, await this.#act('elementHandle', 'evaluate', asked, options));
  }
  /** The first element there is now, or null. */
  async _hold() {
    const asked = { ...pageCall('(elements) => elements[0] ?? null', 'elements', undefined, { keep: true }), all: true };
    return hold(this._page, await this.#act('elementHandle', 'evaluate', asked)).asElement();
  }
  async elementHandles() {
    const asked = { ...pageCall('(elements) => elements', 'elements', undefined, { keep: true }), all: true };
    return holdAll(hold(this._page, await this.#act('elementHandles', 'evaluate', asked)));
  }

  #read(name, property, options, extra) {
    return this.#act(name, 'read', { property, ...extra }, options);
  }
  count() {
    return this.#read('count', 'count');
  }
  allTextContents() {
    return this.#read('allTextContents', 'all_text');
  }
  allInnerTexts() {
    return this.#read('allInnerTexts', 'all_inner_text');
  }
  textContent(options) {
    return this.#read('textContent', 'text', options);
  }
  ariaSnapshot(options) {
    return this.#read('ariaSnapshot', 'aria', options);
  }
  innerText(options) {
    return this.#read('innerText', 'inner_text', options);
  }
  innerHTML(options) {
    return this.#read('innerHTML', 'html', options);
  }
  inputValue(options) {
    return this.#read('inputValue', 'value', options);
  }
  getAttribute(name, options) {
    return this.#read('getAttribute', 'attribute', options, { name });
  }
  boundingBox(options) {
    return this.#read('boundingBox', 'box', options);
  }
  isVisible() {
    return this.#read('isVisible', 'visible');
  }
  isHidden() {
    return this.#read('isHidden', 'hidden');
  }
  isChecked(options) {
    return this.#read('isChecked', 'checked', options);
  }
  isDisabled(options) {
    return this.#read('isDisabled', 'disabled', options);
  }
  isEnabled(options) {
    return this.#read('isEnabled', 'enabled', options);
  }
  isEditable(options) {
    return this.#read('isEditable', 'editable', options);
  }
  screenshot(options) {
    return this._page._picture(`${this.title}.screenshot()`, options, this.parts);
  }
}

/** Finds elements inside the frame that an element such as an `<iframe>` shows. */
class FrameLocator extends Finders(Object) {
  #owner;
  constructor(owner) {
    super();
    this.#owner = owner;
    return strictApi(this, 'frameLocator');
  }
  _find(parts, title) {
    return new Locator(this.#owner._page, join([...this.#owner.parts, { kind: 'frame' }], parts), `${this.#owner}.${title}`);
  }
  toString() {
    return this.#owner.title;
  }
  owner() {
    return this.#owner;
  }
  first() {
    return new FrameLocator(this.#owner.first());
  }
  last() {
    return new FrameLocator(this.#owner.last());
  }
  nth(index) {
    return new FrameLocator(this.#owner.nth(index));
  }
}

export { Finders, timeLeft };
