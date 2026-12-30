// Values of a page that stay there, held by the test.
import { apiCall, current, strictApi } from './current.mjs';
import { Locator } from './locator.mjs';
import { inPage, pack, unpack, untilInPage } from './values.mjs';

/**
 * What the plugin needs to run a function of the test. `given` are its arguments, `before` the handles before those in
 * `argument`; with `keep` the answer stays in the page. With `polling` it runs until it answers with something.
 */
export function pageCall(code, given, argument, { before = [], keep = false, polling } = {}) {
  const handles = before.map(({ _object }) => _object);
  const packed = pack(argument, (item) => {
    if (!(item instanceof JSHandle)) return undefined;
    if (!item._object) return pack(item._value);
    return { $: 'handle', index: handles.push(item._object) - 1 };
  });
  const fn = polling ? untilInPage(code, polling.every) : inPage(code, given, { handles: handles.length, keep });
  return { function: fn, argument: packed, ...(keep && { keep }), ...(handles.length && { handles }) };
}

/** The handle of an answer that was kept. */
export function hold(page, kept) {
  const handle = kept?.is_element ? new ElementHandle(page, kept) : new JSHandle(page, kept);
  // Nobody could find the same object again later.
  handle._api = strictApi(handle, handle._name, () => current.journal && (current.journal.cannotRepeat = true));
  return handle._api;
}

/** The members of a list that is held. */
export async function holdAll(list) {
  const { value: length } = await list._property('length');
  const held = [];
  for (let index = 0; index < length; index++) held.push((await list._property(index)).handle);
  await list.dispose();
  return held;
}

class JSHandle {
  _name = 'jsHandle';
  #disposed = false;
  #shown;
  constructor(page, kept) {
    this._page = page;
    this._frame = kept?.frame ?? undefined;
    this._held = kept?.object ?? undefined;
    this._value = valueOf(kept);
    this.#shown = kept?.shown ?? String(this._value);
  }

  /** Nothing for what is not an object, which `_value` is then. */
  get _object() {
    if (this.#disposed) throw new Error('JSHandle is disposed!');
    return this._held;
  }
  #ask(name, fn, argument, keep) {
    const asked = this._object
      ? pageCall(fn, 'handles[0], argument', argument, { before: [this], keep })
      : pageCall(fn, '...argument', [this._value, argument], { keep });
    if (this._frame) asked.within = [{ kind: 'frame', id: this._frame }];
    return apiCall(`${this._name}.${name}()`, () => this._page._call('evaluate', asked));
  }
  async _property(name) {
    const handle = hold(this._page, await this.#ask('getProperty', '(value, name) => value[name]', name, true));
    return { handle, value: handle._value };
  }

  async evaluate(fn, argument) {
    return unpack(await this.#ask('evaluate', fn, argument));
  }
  async evaluateHandle(fn, argument) {
    return hold(this._page, await this.#ask('evaluateHandle', fn, argument, true));
  }
  async jsonValue() {
    return this._object ? unpack(await this.#ask('jsonValue', '(value) => value')) : this._value;
  }
  async getProperty(name) {
    return (await this._property(name)).handle;
  }
  async getProperties() {
    const members = new Map();
    for (const name of await this.evaluate('(value) => Object.keys(value)')) members.set(name, await this.getProperty(name));
    return members;
  }
  asElement() {
    return null;
  }
  async dispose() {
    if (this.#disposed) return;
    this.#disposed = true;
    if (this._held) await this._page._ask('release', { object: this._held, frame: this._frame });
  }
  toString() {
    return this.#shown;
  }
}

function valueOf(kept) {
  if (!kept) return null;
  if (kept.unserializable) return kept.unserializable.endsWith('n') ? BigInt(kept.unserializable.slice(0, -1)) : Number(kept.unserializable);
  return kept.is_undefined ? undefined : (kept.value ?? null);
}

class ElementHandle extends JSHandle {
  _name = 'elementHandle';
  get _locator() {
    return new Locator(this._page, [{ kind: 'node', object: this._object, frame: this._frame }], 'elementHandle');
  }
  toString() {
    return `JSHandle@${super.toString()}`;
  }
  asElement() {
    return this._api;
  }
  async ownerFrame() {
    return this._page._frame(this._frame);
  }
  async contentFrame() {
    const id = await this._page._ask('content_frame', { object: this._object, frame: this._frame });
    return id ? this._page._frame(id) : null;
  }
  $(selector) {
    return this._locator.locator(selector)._hold();
  }
  $$(selector) {
    return this._locator.locator(selector).elementHandles();
  }
  $eval(selector, fn, argument) {
    return this._locator.locator(selector).first().evaluate(fn, argument);
  }
  $$eval(selector, fn, argument) {
    return this._locator.locator(selector).evaluateAll(fn, argument);
  }
  waitForSelector(selector, options) {
    return waitAndHold(this._locator.locator(selector), options);
  }
}
for (const name of [
  'boundingBox', 'check', 'click', 'dblclick', 'dispatchEvent', 'fill', 'focus', 'getAttribute', 'hover', 'innerHTML', 'innerText', 'inputValue', 'isChecked',
  'isDisabled', 'isEditable', 'isEnabled', 'isHidden', 'isVisible', 'press', 'screenshot', 'scrollIntoViewIfNeeded', 'selectOption', 'selectText',
  'setChecked', 'setInputFiles', 'tap', 'textContent', 'type', 'uncheck',
]) {
  ElementHandle.prototype[name] = function (...args) {
    return this._locator[name](...args);
  };
}

/** What `waitForSelector` does. */
export async function waitAndHold(locator, { strict, ...options } = {}) {
  const wanted = strict ? locator : locator.first();
  await wanted.waitFor(options);
  return ['hidden', 'detached'].includes(options.state) ? null : wanted._hold();
}
