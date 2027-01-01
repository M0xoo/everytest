// Typing: every key with its events, and what it does to the text.

const keyboard = {
  held: { ctrlKey: false, shiftKey: false, altKey: false, metaKey: false },
  /** What `Cypress.Keyboard.defaults` says. */
  delay: null,
  letGo() {
    for (const name of Object.keys(this.held)) this.held[name] = false;
  },
};

const MODIFIERS = { alt: 'altKey', option: 'altKey', ctrl: 'ctrlKey', control: 'ctrlKey', meta: 'metaKey', command: 'metaKey', cmd: 'metaKey', shift: 'shiftKey' };
const MODIFIER_KEYS = { altKey: ['Alt', 'AltLeft', 18], ctrlKey: ['Control', 'ControlLeft', 17], metaKey: ['Meta', 'MetaLeft', 91], shiftKey: ['Shift', 'ShiftLeft', 16] };
/** By the name between braces: key, code, number. */
const NAMED = {
  backspace: ['Backspace', 'Backspace', 8], del: ['Delete', 'Delete', 46], downarrow: ['ArrowDown', 'ArrowDown', 40], end: ['End', 'End', 35], enter: ['Enter', 'Enter', 13], esc: ['Escape', 'Escape', 27],
  home: ['Home', 'Home', 36], insert: ['Insert', 'Insert', 45], leftarrow: ['ArrowLeft', 'ArrowLeft', 37], pagedown: ['PageDown', 'PageDown', 34], pageup: ['PageUp', 'PageUp', 33], rightarrow: ['ArrowRight', 'ArrowRight', 39], uparrow: ['ArrowUp', 'ArrowUp', 38],
};
const SELECTIONS = ['selectall', 'movetostart', 'movetoend'];
const SIGNS = { ' ': ['Space', 32], '`': ['Backquote', 192], '~': ['Backquote', 192], '-': ['Minus', 189], _: ['Minus', 189], '=': ['Equal', 187], '+': ['Equal', 187], '[': ['BracketLeft', 219], '{': ['BracketLeft', 219], ']': ['BracketRight', 221], '}': ['BracketRight', 221], '\\': ['Backslash', 220], '|': ['Backslash', 220], ';': ['Semicolon', 186], ':': ['Semicolon', 186], "'": ['Quote', 222], '"': ['Quote', 222], ',': ['Comma', 188], '<': ['Comma', 188], '.': ['Period', 190], '>': ['Period', 190], '/': ['Slash', 191], '?': ['Slash', 191], ')': ['Digit0', 48], '!': ['Digit1', 49], '@': ['Digit2', 50], '#': ['Digit3', 51], $: ['Digit4', 52], '%': ['Digit5', 53], '^': ['Digit6', 54], '&': ['Digit7', 55], '*': ['Digit8', 56], '(': ['Digit9', 57] };

const keyOf = (sign) => {
  if (sign === '\n' || sign === '\r') return { key: 'Enter', code: 'Enter', keyCode: 13, text: '\n' };
  if (/[a-z]/i.test(sign)) return { key: sign, code: `Key${sign.toUpperCase()}`, keyCode: sign.toUpperCase().charCodeAt(0), text: sign };
  if (/\d/.test(sign)) return { key: sign, code: `Digit${sign}`, keyCode: sign.charCodeAt(0), text: sign };
  const [code = '', keyCode = 0] = SIGNS[sign] ?? [];
  return { key: sign, code, keyCode, text: sign };
};

/** What to press for a text: keys, held keys, and jumps of the caret. */
const parseKeys = (text, isParsed) => {
  if (!isParsed) return [...text].map((sign) => ({ keys: [keyOf(sign)] }));
  const steps = [];
  for (const [part] of text.matchAll(/\{\{\}|\{[^{}]+\}|[\s\S]/gu)) {
    if (part === '{{}') steps.push({ keys: [keyOf('{')] });
    else if (part.length > 1 && part.startsWith('{') && part.endsWith('}')) {
      const words = part.slice(1, -1).split(/\+(?=.)/);
      const names = words.map((word) => word.toLowerCase());
      if (words.length === 1 && SELECTIONS.includes(names[0])) steps.push({ jump: names[0] });
      else if (words.length === 1 && MODIFIERS[names[0]]) steps.push({ hold: MODIFIERS[names[0]] });
      else {
        const known = words.map((word, index) => {
          if (MODIFIERS[names[index]]) return { hold: MODIFIERS[names[index]] };
          if (NAMED[names[index]]) {
            const [key, code, keyCode] = NAMED[names[index]];
            return { key, code, keyCode, text: key === 'Enter' ? '\n' : null };
          }
          if (word.length === 1 && words.length > 1) return keyOf(word);
          return stop(`Special character sequence: \`${part}\` is not recognized. Available sequences are: \`selectAll, moveToStart, moveToEnd, del, backspace, esc, enter, rightArrow, leftArrow, upArrow, downArrow, home, end, insert, pageUp, pageDown, {, alt, option, ctrl, control, meta, command, cmd, shift\`\n\nIf you want to skip parsing special character sequences and type the text exactly as written, pass the option: \`{ parseSpecialCharSequences: false }\``);
        });
        steps.push({ keys: known, isTogether: words.length > 1 });
      }
    } else steps.push({ keys: [keyOf(part)] });
  }
  return steps;
};

const DATES = {
  date: [/^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])$/, 'YYYY-MM-DD'], month: [/^\d{4}-(0[1-9]|1[0-2])$/, 'YYYY-MM'], week: [/^\d{4}-W(0[1-9]|[1-4]\d|5[0-3])$/, 'YYYY-Www'],
  time: [/^([01]\d|2[0-3]):[0-5]\d(:[0-5]\d(\.\d{1,3})?)?$/, 'HH:mm`, `HH:mm:ss` or `HH:mm:ss.SSS'], 'datetime-local': [/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(:\d{2}(\.\d{1,3})?)?$/, 'YYYY-MM-DDThh:mm'],
};
const TEXTLESS = ['checkbox', 'radio', 'button', 'submit', 'reset', 'image', 'hidden'];
const isTextField = (element) => nameOf(element) === 'textarea' || (nameOf(element) === 'input' && !TEXTLESS.includes(element.type));
const isTypeable = (element) => isTextField(element) || element.isContentEditable || ['body', 'html'].includes(nameOf(element)) || isFocusable(element) || page.document.designMode === 'on';

const TYPEABLE = ['a[href]', 'area[href]', 'input', 'select', 'textarea', 'button', 'iframe', '[tabindex]', '[contenteditable]'];
const CLEARABLE = () =>
  isVersion(16)
    ? 'A clearable element is one of the following:\n  - a `<textarea>`\n  - an `<input>` with no `type`, or with a `type` of `text`, `password`, `email`, `number`, `date`, `week`, `month`, `time`, `datetime`, `datetime-local`, `search`, `url`, `tel`\n  - an element made editable by `contenteditable`, or any element in a document with `designMode` set to `on`'
    : `A clearable element matches one of the following selectors:\n  ${TYPEABLE.map((one) => `'${one}'`).join('\n  ')}`;

const canSelect = (element) => ['text', 'search', 'url', 'tel', 'password', 'textarea'].includes(element.type);

/** The setter the browser has itself, as frameworks put their own on elements. */
const writeValue = (element, value) => {
  const win = element.ownerDocument.defaultView;
  const { prototype } = nameOf(element) === 'textarea' ? win.HTMLTextAreaElement : win.HTMLInputElement;
  Object.getOwnPropertyDescriptor(prototype, 'value').set.call(element, value);
};

const carets = new WeakMap();
const caretOf = (element) => {
  if (canSelect(element)) return [element.selectionStart, element.selectionEnd];
  const known = carets.get(element);
  const end = element.value.length;
  return known && known.value === element.value ? [known.start, known.end] : [end, end];
};
const setCaret = (element, start, end = start) => {
  if (canSelect(element)) element.setSelectionRange(start, end);
  else carets.set(element, { value: element.value, start, end });
};
/** A number field shows less than what was typed while it is no number yet. */
const drafts = new WeakMap();

const change = (element, kind, data, edit) => {
  const doc = element.ownerDocument;
  const { isPrevented } = send(element, 'InputEvent', 'beforeinput', { inputType: kind, data });
  if (isPrevented) return false;
  if (!element.readOnly && kind.startsWith('insert')) {
    const event = doc.createEvent('TextEvent');
    event.initTextEvent('textInput', true, true, doc.defaultView, data ?? '↵');
    if (!dispatched(element, event)) return false;
  }
  if (element.isContentEditable) {
    const ways = { insertText: ['insertText', data], insertLineBreak: ['insertLineBreak'], insertParagraph: ['insertText', '\n'], deleteContentBackward: ['delete'], deleteContentForward: ['forwardDelete'] };
    const [command, value] = ways[kind] ?? [];
    return doc.execCommand(command, false, value);
  }
  if (!isTextField(element)) return false;
  const [start, end] = caretOf(element);
  const isNumber = element.type === 'number';
  const before = isNumber ? (drafts.get(element) ?? element.value) : element.value;
  const [from, to] = isNumber && drafts.has(element) && start === end ? [before.length, before.length] : [start, end];
  const [value, at] = edit(before, from, to);
  if (value === before) return false;
  if (isNumber) {
    drafts.set(element, value);
    writeValue(element, value);
    if (element.value === value) drafts.delete(element);
  } else writeValue(element, value);
  setCaret(element, Math.min(at, element.value.length));
  send(element, 'InputEvent', 'input', { data, cancelable: false });
  return true;
};

const insert = (element, text) => {
  if (isTextField(element)) {
    if (element.type === 'number' && !/[-+\deE.]/.test(text)) return false;
    const limit = element.maxLength;
    return change(element, 'insertText', text, (value, start, end) => {
      if (limit >= 0 && value.length - (end - start) >= limit) return [value, start];
      return [value.slice(0, start) + text + value.slice(end), start + text.length];
    });
  }
  return change(element, 'insertText', text);
};

const moveCaret = (element, where) => {
  if (isTextField(element)) {
    const { length } = element.value;
    const [start, end] = caretOf(element);
    const at = { ArrowLeft: start === end ? Math.max(0, start - 1) : start, ArrowRight: start === end ? Math.min(length, end + 1) : end, Home: element.value.lastIndexOf('\n', start - 1) + 1, End: element.value.indexOf('\n', end) < 0 ? length : element.value.indexOf('\n', end) }[where];
    if (at !== undefined) setCaret(element, at);
    if (where === 'ArrowUp' || where === 'ArrowDown') stepNumber(element, where === 'ArrowUp' ? 1 : -1);
  } else if (element.isContentEditable) {
    const [way, unit] = { ArrowLeft: ['backward', 'character'], ArrowRight: ['forward', 'character'], ArrowUp: ['backward', 'line'], ArrowDown: ['forward', 'line'], Home: ['backward', 'lineboundary'], End: ['forward', 'lineboundary'] }[where];
    element.ownerDocument.getSelection().modify('move', way, unit);
  }
};
const stepNumber = (element, by) => {
  if (nameOf(element) === 'textarea') return setCaret(element, by < 0 ? element.value.length : 0);
  if (element.type !== 'number') return;
  if (by > 0) element.stepUp();
  else element.stepDown();
  send(element, 'Event', 'input', { cancelable: false });
  send(element, 'Event', 'change', { cancelable: false });
};

const jump = (element, where) => {
  if (isTextField(element)) {
    const { length } = element.value;
    if (where === 'selectall' && canSelect(element)) element.select();
    else setCaret(element, where === 'movetoend' ? length : 0, where === 'movetostart' ? 0 : length);
  } else {
    const selection = element.ownerDocument.getSelection();
    selection.selectAllChildren(editableHost(element) ?? element);
    if (where === 'movetostart') selection.collapseToStart();
    if (where === 'movetoend') selection.collapseToEnd();
  }
};

/** Enter sends the form around what has the focus when it has a button for that, or a single field: also after the button that has the focus was pressed. */
const submitBy = (element) => {
  const form = element.form ?? element.closest?.('form');
  if (!form) return;
  const button = [...form.elements].find((one) => (nameOf(one) === 'button' && one.type === 'submit') || (nameOf(one) === 'input' && one.type === 'submit'));
  const fields = [...form.elements].filter((one) => nameOf(one) === 'input' && !TEXTLESS.includes(one.type));
  if (!button && fields.length > 1) return;
  if (button) {
    if (!isDisabled(button)) button.click();
    return;
  }
  const { isPrevented } = send(form, 'Event', 'submit', { composed: false });
  if (!isPrevented) form.ownerDocument.defaultView.HTMLFormElement.prototype.submit.call(form);
};

const activeOf = (doc) => {
  let { activeElement } = doc;
  while (activeElement?.shadowRoot?.activeElement) ({ activeElement } = activeElement.shadowRoot);
  return activeElement ?? doc.body;
};

/** The click that a key makes. Only the element itself and what listens on the way to it hear it, and nothing can prevent it. */
const clickByKey = (element) => send(element, 'PointerEvent', 'click', { view: null, bubbles: false, cancelable: false });
const PRESSED_BY_ENTER = 'button, input:is([type="button"], [type="submit"], [type="reset"], [type="image"])';
const PRESSED_BY_SPACE = `${PRESSED_BY_ENTER}, input:is([type="checkbox"], [type="radio"])`;

class Typist {
  /** `aim` gets the keys, whatever has the focus. */
  constructor(doc, aim) {
    this.doc = doc;
    this.aim = aim;
    this.changed = false;
    /** Whether the browser itself made a click of the last key. */
    this.isClicked = false;
    /** The keys that this command holds down. */
    this.holds = new Set();
  }
  get target() {
    return this.aim ?? activeOf(this.doc);
  }
  event(type, { key, code, keyCode }, more) {
    const target = this.target;
    const init = { key, code, location: /Left$/.test(code) && key !== 'ArrowLeft' ? 1 : 0, repeat: false, ...keyboard.held, ...more };
    const event = eventOf(target.ownerDocument.defaultView, 'KeyboardEvent', type, init);
    const number = type === 'keypress' ? (more.charCode ?? 0) : keyCode;
    // Its constructor leaves these at 0.
    for (const [name, value] of Object.entries({ keyCode: number, which: number, charCode: type === 'keypress' ? number : 0 })) Object.defineProperty(event, name, { value });
    const win = target.ownerDocument.defaultView;
    const hear = (click) => (this.isClicked ||= click.target === target);
    win.addEventListener('click', hear, true);
    const isAllowed = dispatched(target, event);
    win.removeEventListener('click', hear, true);
    return isAllowed;
  }
  hold(name) {
    const [key, code, keyCode] = MODIFIER_KEYS[name];
    if (keyboard.held[name]) return;
    keyboard.held[name] = true;
    this.holds.add(name);
    this.event('keydown', { key, code, keyCode });
  }
  release(name) {
    if (!keyboard.held[name]) return;
    const [key, code, keyCode] = MODIFIER_KEYS[name];
    keyboard.held[name] = false;
    this.event('keyup', { key, code, keyCode });
  }
  /** Keys pressed together, as `{ctrl+a}`, are a shortcut and type nothing. */
  down(key, isShortcut) {
    this.isClicked = false;
    const shown = { Typed: key.text?.length === 1 && key.key !== 'Enter' ? key.text : `{${key.key.toLowerCase()}}`, 'Target Element': this.target, 'Active Modifiers': modifiersInLog(), Details: `{ code: ${key.code}, which: ${key.keyCode} }`, 'Prevented Default': null, fired: [] };
    state.current?.events?.keys.push(shown);
    const isAllowed = this.event('keydown', key);
    if (!isAllowed) shown['Prevented Default'] = true;
    if (!isAllowed) return;
    if (key.text && !isShortcut) {
      const charCode = key.key === 'Enter' ? 13 : key.text.charCodeAt(0);
      if (!this.event('keypress', key, { charCode })) return;
    }
    this.act(key, isShortcut);
  }
  act({ key, text }, isShortcut) {
    const { target } = this;
    rememberField(target);
    const drop = (kind, edit) => change(target, kind, null, edit);
    if (key === 'Enter') {
      if (isTextField(target) && nameOf(target) === 'input') send(target, 'InputEvent', 'beforeinput', { inputType: 'insertLineBreak' });
      if (nameOf(target) === 'textarea') this.changed = change(target, 'insertLineBreak', null, (value, start, end) => [`${value.slice(0, start)}\n${value.slice(end)}`, start + 1]) || this.changed;
      else if (target.isContentEditable) change(target, 'insertParagraph', null);
      else if (isTextField(target)) {
        this.commit();
        submitBy(target);
      } else {
        if (!this.isClicked && target.matches(PRESSED_BY_ENTER)) clickByKey(target);
        submitBy(target);
      }
    } else if (key === 'Backspace') {
      this.changed = drop('deleteContentBackward', (value, start, end) => (start === end ? [value.slice(0, Math.max(0, start - 1)) + value.slice(end), Math.max(0, start - 1)] : [value.slice(0, start) + value.slice(end), start])) || this.changed;
    } else if (key === 'Delete') {
      this.changed = drop('deleteContentForward', (value, start, end) => (start === end ? [value.slice(0, start) + value.slice(end + 1), start] : [value.slice(0, start) + value.slice(end), start])) || this.changed;
    } else if (/^(Arrow|Home|End)/.test(key)) moveCaret(target, key);
    else if (text && !isShortcut) this.changed = insert(target, text) || this.changed;
  }
  up(key) {
    this.isClicked = false;
    this.event('keyup', key);
    const { target } = this;
    if (key.key === ' ' && !this.isClicked && target.matches?.(PRESSED_BY_SPACE)) clickByKey(target);
  }
  /** What was typed counts as a change once it is left or sent. */
  commit() {
    if (!this.changed) return;
    const { target } = this;
    this.changed = false;
    pending.delete(target);
    if (isTextField(target)) send(target, 'Event', 'change', { cancelable: false, composed: false });
  }
}

/** Fields that were typed into, with the text they had when the focus came: leaving them is a change. */
let pending = new WeakMap();
const rememberField = (element) => {
  if (isTextField(element) && !pending.has(element)) pending.set(element, element.value);
};
/** What one test typed is no change for the next. */
const forgetFields = () => {
  pending = new WeakMap();
};
/** Says that a field was changed, before it loses the focus to a command or a script. One that goes or is hidden says nothing. */
const leave = (element) => {
  if (!element || !pending.has(element)) return;
  const before = pending.get(element);
  pending.delete(element);
  if (before !== element.value) send(element, 'Event', 'change', { cancelable: false, composed: false });
};

const typeInto = async (command, text, options, aim) => {
  const steps = parseKeys(text, options.parseSpecialCharSequences !== false);
  const { document: doc } = page;
  const typist = new Typist(doc, aim);
  const delay = options.delay ?? setting('keystrokeDelay') ?? keyboard.delay ?? (isVersion(16) ? 0 : 10);
  if (typeof delay !== 'number' || delay < 0 || Number.isNaN(delay)) stop(`The \`cy.type()\` \`delay\` option must be 0 (zero) or a positive number. You passed: \`${delay}\``);
  for (const [index, step] of steps.entries()) {
    if (index) await (delay ? wait(delay) : breathe());
    if (step.jump) {
      jump(typist.target, step.jump);
      // The browser tells of a selection when it draws.
      if (!isVersion(16)) await page.nextFrame();
    } else if (step.hold) typist.hold(step.hold);
    else {
      const held = step.keys.filter(({ hold }) => hold);
      const keys = step.keys.filter(({ hold }) => !hold);
      for (const { hold } of held) typist.hold(hold);
      const isShortcut = held.length > 0 && keyboard.held.ctrlKey + keyboard.held.altKey + keyboard.held.metaKey > 0;
      for (const key of keys) typist.down(key, isShortcut);
      for (const key of keys) typist.up(key);
      for (const { hold } of held.toReversed()) typist.release(hold);
    }
  }
  if (options.release !== false) for (const name of typist.holds) typist.release(name);
};

const typed = async (command, subject, text, options) => {
  command.limit = Infinity;
  if (subject.length > 1) stop(`\`cy.${command.name}()\` can only be called on a single element. Your subject contained ${subject.length} elements.`);
  if (typeof text !== 'string' && typeof text !== 'number') stop(`\`cy.type()\` can only accept a string or number. You passed in: \`${describeSubject(text)}\``);
  if (text === '') stop('`cy.type()` cannot accept an empty string. You need to actually type something.');
  const [first] = subject;
  const [pattern, form] = DATES[nameOf(first) === 'input' ? first.type : ''] ?? [];
  if (pattern) {
    const value = String(text).replace(/\{.*?\}/g, '');
    if (!pattern.test(value) || Number.isNaN(Date.parse(first.type === 'date' ? value : '2000-01-01'))) stop(`Typing into a \`${first.type}\` input with \`cy.type()\` requires a valid ${first.type} with the format \`${form}\`. You passed: \`${text}\``);
  }
  const isWhole = ['body', 'html'].includes(nameOf(first));
  const { document: doc } = page;
  const hideIn = (field) => field?.type === 'password' && say('secrets', { values: [String(text), String(text).replace(/\{.*?\}/g, '')] });
  hideIn(first);
  const isFocused = (element) => activeOf(doc) === element || Boolean(editableHost(element)?.contains(activeOf(doc)));
  // A page may give it the focus while it is waited for.
  const { element, target, point } = isWhole ? {} : await ready(command, options, undefined, { mayBeReadonly: false });
  const hasFocus = element && (isFocused(element) || isFocused(target));
  if (hasFocus) command.left = { ...command.left, point: undefined, isThere: true };
  if (element && !hasFocus) {
    moveTo(options.force ? element : target, point);
    let isTold = false;
    press(options.force ? element : target, point, { isForced: Boolean(options.force), onFocus: (hasFocus) => { isTold = hasFocus; } });
    if (options.force && !isTold && !isDisabled(element)) focusOrSay(element);
    // The keys go to what has the focus now, whatever that is. By force they go to the element, so that has to take them.
    if (options.force ? !element.matches(TYPEABLE.join(', ')) && !element.isContentEditable : [null, doc.body].includes(activeOf(doc))) {
      if (isTextField(first) || first.isContentEditable) stop(`\`cy.type()\` failed because it targeted a disabled element.\n\nThe element typed into was:\n\n  > ${shortHtml(first)}\n\nEnsure the element does not have an attribute named \`disabled\` before typing into it.`);
      stop(`\`cy.type()\` failed because it requires a valid typeable element.\n\nThe element typed into was:\n\n  > \`${shortHtml(first)}\`\n\n  A typeable element matches one of the following selectors:\n  ${TYPEABLE.map((one) => `\`${one}\``).join('\n  ')}`);
    }
    const field = isTextField(element) && options.force ? element : activeOf(doc);
    if (field && isTextField(field) && !carets.has(field)) setCaret(field, field.value.length);
    await page.nextFrame();
    await breathe();
  }
  hideIn(activeOf(doc));
  const now = isWhole ? null : command.ask()[0];
  if (now) rememberField(isTextField(now) ? now : activeOf(doc));
  if (pattern) {
    const value = String(text).replace(/\{.*?\}/g, '');
    writeValue(now, value);
    send(now, 'Event', 'input', { cancelable: false });
    send(now, 'Event', 'change', { cancelable: false, composed: false });
    pending.delete(now);
  } else await typeInto(command, String(text), options, options.force && now && !now.contains(activeOf(doc)) ? now : undefined);
  await settle();
};

action('type', async function (subject, text, options = {}) {
  await typed(this, subject, text, options);
}, { subject: 'element' });

action('clear', async function (subject, options = {}) {
  this.limit = Infinity;
  const { ask } = this;
  await retry(() => {
    for (const element of ask().toArray()) {
      if (!isTextField(element) && !element.isContentEditable) {
        stop(`\`cy.clear()\` failed because it requires a valid clearable element.\n\nThe element cleared was:\n\n  > \`${shortHtml(element)}\`\n\n${CLEARABLE()}`);
      }
    }
  }, options.timeout ?? setting('defaultCommandTimeout'));
  for (const element of subject.toArray()) {
    if (subject.length > 1) this.ask = () => $(element);
    if (DATES[element.type]) {
      const { element: now } = await ready(this, options, undefined, { mayBeReadonly: false });
      focusOn(now);
      writeValue(now, '');
      send(now, 'Event', 'input', { cancelable: false });
      send(now, 'Event', 'change', { cancelable: false, composed: false });
      await settle();
    } else await typed(this, $(element), '{selectall}{del}', options);
  }
  this.ask = ask;
}, { subject: 'element' });

if (window.__everytest_given.major >= 14) parent('press', async function (key, options = {}) {
  this.limit = Infinity;
  void options;
  await call('press', { key });
  await settle();
  this.keeps = null;
  return null;
});
