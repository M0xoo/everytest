// What is done to elements: they are waited for, scrolled to, and get the events that a browser would send.

const POSITIONS = {
  topLeft: [0, 0], top: [0.5, 0], topRight: [1, 0], left: [0, 0.5], center: [0.5, 0.5], right: [1, 0.5], bottomLeft: [0, 1], bottom: [0.5, 1], bottomRight: [1, 1],
};
/** A point in an element, in the middle of a pixel at its edges. */
const pointIn = (element, place = 'center') => {
  const { left, top, width, height } = element.getClientRects()[0] ?? element.getBoundingClientRect();
  if (typeof place === 'object') return { x: left + place.x, y: top + place.y };
  const known = POSITIONS[place];
  if (!known) stop(`Invalid position argument: \`${place}\`. Position may only be topLeft, top, topRight, left, center, right, bottomLeft, bottom, bottomRight.`);
  const [across, down] = known;
  const at = (start, length, part) => (part === 1 ? Math.max(start, Math.ceil(start + length) - 1) : part === 0 ? Math.ceil(start) : Math.floor(start + length * part));
  return { x: at(left, width, across), y: at(top, height, down) };
};

/** `position, options` or `x, y, options`, as many commands take them. */
const placed = (given) => {
  const options = given.findLast((one) => one && typeof one === 'object') ?? {};
  const rest = given.filter((one) => one !== options && one !== undefined);
  if (typeof rest[0] === 'number' && typeof rest[1] === 'number') return [{ x: rest[0], y: rest[1] }, options];
  return [rest[0], options];
};

const eventOf = (win, kind, type, init) => new win[kind](type, { bubbles: true, cancelable: true, composed: true, view: win, ...init });
const send = (element, kind, type, init) => {
  const event = eventOf(element.ownerDocument.defaultView, kind, type, init);
  return { event, isPrevented: !element.dispatchEvent(event) };
};

const failure = (command, why) => `\`cy.${command.name}()\` failed because ${why}\n\nFix this problem, or use \`{force: true}\` to disable error checking.`;

/** Whether an element, or a disabled fieldset around it, refuses events. */
const isDisabled = (element) => element.matches(':disabled');

const scrollInto = (element, behavior) => {
  if (behavior === false) return;
  const block = { top: 'start', bottom: 'end', center: 'center', nearest: 'nearest' }[behavior] ?? 'start';
  element.scrollIntoView({ block, inline: 'nearest', behavior: 'instant' });
};

const lastPlaces = new WeakMap();
/** Whether an element is where it was a moment ago. */
const standsStill = async (element) => {
  const limit = setting('animationDistanceThreshold') ?? 5;
  const read = () => {
    const { left, top } = element.getBoundingClientRect();
    return { left, top };
  };
  const before = read();
  if (!element.getAnimations().length && !isInMotion(element)) return true;
  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  const after = read();
  lastPlaces.set(element, after);
  return Math.hypot(after.left - before.left, after.top - before.top) <= limit;
};
const isInMotion = (element) => {
  for (let one = element; one; one = parentOf(one)) if (one.getAnimations().some(({ playState }) => playState === 'running')) return true;
  // Scripts move elements too, which only shows by looking twice.
  const last = lastPlaces.get(element);
  const { left, top } = element.getBoundingClientRect();
  lastPlaces.set(element, { left, top });
  return Boolean(last) && (last.left !== left || last.top !== top);
};

/**
 * Waits until something can be done to the element at a point of it, and answers both. Every look asks for the element anew.
 */
const ready = async (command, options, place, { mayBeReadonly = true, mayBeCovered = false, isScrolled = true } = {}) => {
  const timeout = options.timeout ?? setting('defaultCommandTimeout');
  command.set('timeout', timeout);
  const force = options.force ?? false;
  return retry(async () => {
    const subject = command.ask();
    const element = isJQuery(subject) ? subject[0] : subject;
    const shown = describeElement(element);
    if (force) return { element, subject, point: pointIn(element, place), target: element };
    if (isScrolled) scrollInto(element, options.scrollBehavior ?? setting('scrollBehavior'));
    const style = styleOf(element);
    if (whyHidden(element, { checksOpacity: false }) && !(isVersion(16) && false)) stop(failure(command, `this element is not visible:\n\n\`${element.outerHTML.slice(0, 100)}\`\n\n${hiddenBecause(element)}`));
    if (isDisabled(element)) stop(failure(command, `this element is \`disabled\`:\n\n\`${element.outerHTML.slice(0, 100)}\``));
    if (style.pointerEvents === 'none' && !mayBeCovered) {
      let holder = element;
      while (parentOf(holder) && styleOf(parentOf(holder)).pointerEvents === 'none') holder = parentOf(holder);
      stop(failure(command, `this element has CSS \`pointer-events: none\`${holder === element ? '' : `, inherited from this element:\n\n\`${describeElement(holder)}\`\n\n`}\n\n\`pointer-events: none\` prevents user mouse interaction.`));
    }
    if (!mayBeReadonly && element.readOnly && element.matches('input, textarea')) stop(failure(command, `this element is readonly:\n\n\`${element.outerHTML.slice(0, 100)}\``));
    if ((options.waitForAnimations ?? setting('waitForAnimations')) !== false && !(await standsStill(element))) {
      stop(`\`cy.${command.name}()\` could not be issued because this element is currently animating:\n\n\`${shown}\`\n\nYou can fix this problem by:\n  - Passing \`{force: true}\` which disables all error checking\n  - Passing \`{waitForAnimations: false}\` which disables waiting on animations\n  - Passing \`{animationDistanceThreshold: 20}\` which decreases the sensitivity`);
    }
    const point = pointIn(element, place);
    if (mayBeCovered) return { element, subject, point, target: element };
    const target = uncovered(command, element, place, options);
    return { element, subject, point: pointIn(element, place), target };
  }, timeout);
};

const hiddenBecause = (element) => {
  const { width, height } = element.getBoundingClientRect();
  for (let one = element; one; one = parentOf(one)) {
    const { display, visibility } = styleOf(one);
    const whose = one === element ? 'it has' : `its parent \`${describeElement(one)}\` has`;
    if (display === 'none') return `This element \`${describeElement(element)}\` is not visible because ${whose} CSS property: \`display: none\``;
    if (visibility === 'hidden' || visibility === 'collapse') return `This element \`${describeElement(element)}\` is not visible because ${whose} CSS property: \`visibility: ${visibility}\``;
  }
  if (!width || !height) return `This element \`${describeElement(element)}\` is not visible because it has an effective width and height of: \`${Math.round(width)} x ${Math.round(height)}\` pixels.`;
  return 'Cypress could not determine why this element is not visible.';
};

/** The element that gets the events at the point: the element or something in it. What is fixed over it is scrolled away from. */
const uncovered = (command, element, place, options) => {
  const doc = element.ownerDocument;
  const look = () => elementAt(element, pointIn(element, place));
  const isOwn = (found) => found && (found === element || element.contains(found) || isInside(found, element));
  let over = look();
  for (let turn = 0; over && !isOwn(over) && options.scrollBehavior !== false && turn < 20; turn++) {
    const fixed = stickyAbove(over);
    if (!fixed) break;
    // Past what stays where it is when the page moves.
    const { height } = fixed.getBoundingClientRect();
    const win = doc.defaultView;
    const before = win.scrollY;
    win.scrollBy({ top: -Math.max(height, 1), behavior: 'instant' });
    if (win.scrollY === before) break;
    over = look();
  }
  if (isOwn(over)) return over;
  const label = element.closest?.('label') ?? null;
  if (label && over && label === over) return over;
  if (!over) stop(failure(command, `the center of this element is hidden from view:\n\n\`${element.outerHTML.slice(0, 100)}\``));
  return stop(failure(command, `this element is being covered by another element:\n\n\`${over.outerHTML.slice(0, 100)}\``.replace(/^this element/, `this element:\n\n\`${element.outerHTML.slice(0, 100)}\`\n\n`)));
};
const isInside = (inner, outer) => {
  for (let one = inner; one; one = parentOf(one)) if (one === outer) return true;
  return false;
};
const stickyAbove = (element) => {
  for (let one = element; one && nameOf(one) !== 'html'; one = parentOf(one)) if (['fixed', 'sticky'].includes(styleOf(one).position)) return one;
  return null;
};

// --- the mouse ---

const mouse = {
  over: null,
  /** Keys that stay down for the next commands. */
  get keys() {
    return keyboard.held;
  },
};
const mouseInit = ({ x, y }, more) => {
  const win = page.window;
  return {
    clientX: x, clientY: y, screenX: x, screenY: y, x, y, pageX: x + win.scrollX, pageY: y + win.scrollY, layerX: x + win.scrollX, layerY: y + win.scrollY,
    ctrlKey: mouse.keys.ctrlKey, shiftKey: mouse.keys.shiftKey, altKey: mouse.keys.altKey, metaKey: mouse.keys.metaKey, ...more,
  };
};
const POINTER = { pointerId: 1, pointerType: 'mouse', isPrimary: true };

const above = (element) => {
  const all = [];
  for (let one = element; one; one = parentOf(one)) all.push(one);
  return all;
};
/** Moves the pointer over an element, and tells those that it leaves and enters. */
const moveTo = (element, point, more = {}) => {
  const last = mouse.over && isAttached(mouse.over) && mouse.over.ownerDocument === element.ownerDocument ? mouse.over : null;
  mouse.over = element;
  const init = mouseInit(point, { button: 0, buttons: 0, detail: 0, ...more });
  const still = { bubbles: false, cancelable: false };
  if (last !== element) {
    const entered = above(element).filter((one) => !last || !isInside(last, one)).toReversed();
    const left = last ? above(last).filter((one) => !isInside(element, one)) : [];
    for (const [kind, prefix, extra] of [['PointerEvent', 'pointer', { ...POINTER, button: -1 }], ['MouseEvent', 'mouse', {}]]) {
      if (last) {
        send(last, kind, `${prefix}out`, { ...init, ...extra, relatedTarget: element });
        for (const one of left) send(one, kind, `${prefix}leave`, { ...init, ...extra, ...still, relatedTarget: element });
      }
      send(element, kind, `${prefix}over`, { ...init, ...extra, relatedTarget: last });
      for (const one of entered) send(one, kind, `${prefix}enter`, { ...init, ...extra, ...still, relatedTarget: last });
    }
  }
  send(element, 'PointerEvent', 'pointermove', { ...init, ...POINTER, button: -1 });
  send(element, 'MouseEvent', 'mousemove', init);
};

const focusOn = (element) => {
  const doc = element.ownerDocument;
  const { activeElement } = doc;
  if (activeElement === element) return;
  element.focus({ preventScroll: true });
};
const focusableFrom = (element) => {
  for (let one = element; one; one = parentOf(one)) if (isFocusable(one) && !one.matches(':disabled')) return one;
  return element.ownerDocument.body;
};

/** One press and release. `button` 2 asks for the menu. */
const press = (element, point, { button = 0, detail = 1, keys = {}, onFocus } = {}) => {
  const buttons = button === 2 ? 2 : 1;
  const init = mouseInit(point, { button, detail, ...keys });
  const at = () => elementAt(element, point) ?? element;
  const disabled = isDisabled(element);
  const pointerDown = send(element, 'PointerEvent', 'pointerdown', { ...init, ...POINTER, buttons, pressure: 0.5, detail: 0 });
  let hasFocus = false;
  if (!pointerDown.isPrevented && !disabled) {
    const target = isAttached(element) ? element : at();
    const { isPrevented } = send(target, 'MouseEvent', 'mousedown', { ...init, buttons });
    if (!isPrevented) {
      const focusable = focusableFrom(target);
      if (['body', 'html'].includes(nameOf(focusable))) focusable.ownerDocument.activeElement?.blur?.();
      else focusOn(focusable);
      hasFocus = true;
      placeCaret(target);
    }
  }
  onFocus?.(hasFocus);
  if (button === 2) send(isAttached(element) ? element : at(), 'PointerEvent', 'contextmenu', { ...init, ...POINTER, buttons: 0 });
  const release = isAttached(element) ? element : at();
  send(release, 'PointerEvent', 'pointerup', { ...init, ...POINTER, buttons: 0, detail: 0 });
  if (!pointerDown.isPrevented && !isDisabled(release)) send(release, 'MouseEvent', 'mouseup', { ...init, buttons: 0 });
  if (!isAttached(release)) return;
  if (button === 2) return void send(release, 'PointerEvent', 'auxclick', { ...init, ...POINTER, buttons: 0 });
  if (!disabled) send(release, 'PointerEvent', 'click', { ...init, ...POINTER, buttons: 0 });
};
/** A press puts the caret at the end, as nothing says between which letters it was. */
const placeCaret = (element) => {
  const host = editableHost(element);
  if (host) {
    const selection = element.ownerDocument.getSelection();
    if (!selection.rangeCount || !host.contains(selection.anchorNode)) {
      selection.selectAllChildren(host);
      selection.collapseToEnd();
    }
  }
};
const editableHost = (element) => {
  if (!element.isContentEditable) return null;
  let host = element;
  while (parentOf(host)?.isContentEditable) host = parentOf(host);
  return host;
};

const KEYS_HELD = (options) => ({
  ...((options.ctrlKey ?? options.controlKey) !== undefined && { ctrlKey: Boolean(options.ctrlKey ?? options.controlKey) }),
  ...((options.altKey ?? options.optionKey) !== undefined && { altKey: Boolean(options.altKey ?? options.optionKey) }),
  ...(options.shiftKey !== undefined && { shiftKey: Boolean(options.shiftKey) }),
  ...((options.metaKey ?? options.commandKey ?? options.cmdKey) !== undefined && { metaKey: Boolean(options.metaKey ?? options.commandKey ?? options.cmdKey) }),
});

/** After something was done the page gets time to act on it: a task and a frame. */
const settle = async () => {
  await breathe();
  await page.stable();
  await new Promise((resolve) => {
    const timer = pristine.setTimeout(resolve, 50);
    requestAnimationFrame(() => {
      pristine.clearTimeout(timer);
      resolve();
    });
  });
  await breathe();
  await page.stable();
};

/** Does something to one element, or to each when that is asked for. */
const eachOf = async (command, options, act) => {
  const all = command.ask();
  const count = isJQuery(all) ? all.length : 1;
  if (count > 1 && !options.multiple) {
    stop(`\`cy.${command.name}()\` can only be called on a single element. Your subject contained ${count} elements. Pass \`{ multiple: true }\` if you want to serially click each element.`);
  }
  if (count === 1) return act(command.ask);
  for (const element of all.toArray()) await act(() => $(element));
};

const clicking = (name, doIt) =>
  action(name, async function (_, ...given) {
    const [place, options] = placed(given);
    this.limit = Infinity;
    const { ask } = this;
    if (typeof place === 'string' && !(place in POSITIONS)) pointIn(page.document.body, place);
    if (isJQuery(this.subject) && this.subject.is('option')) stop(`\`cy.${name}()\` cannot be called on an \`<option>\` element. Use \`cy.select()\` command instead to change the value.`);
    await eachOf(this, options, async (one) => {
      this.ask = one;
      const { target, element, point } = await ready(this, options, place);
      moveTo(options.force ? element : target, point, KEYS_HELD(options));
      doIt(options.force ? element : (elementAt(element, point) ?? target), point, KEYS_HELD(options));
      await settle();
    });
    this.ask = ask;
  }, { subject: 'element', checksLater: true });
clicking('click', (element, point, keys) => press(element, point, { keys }));
clicking('dblclick', (element, point, keys) => {
  press(element, point, { keys, detail: 1 });
  press(element, point, { keys, detail: 2 });
  if (!isDisabled(element)) send(element, 'MouseEvent', 'dblclick', mouseInit(point, { detail: 2, button: 0, buttons: 0, ...keys }));
});
clicking('rightclick', (element, point, keys) => press(element, point, { keys, button: 2 }));

action('hover', async function (_, ...given) {
  if (!isVersion(16)) stop('`cy.hover()` is not currently supported.\n\nHowever there is usually a workaround.');
  const [place, options] = placed(given);
  this.limit = Infinity;
  const { target, point } = await ready(this, options, place);
  await call('hover', pageToWindow(point));
  mouse.over = target;
  await settle();
}, { subject: 'element' });
const pageToWindow = ({ x, y }) => {
  const { left, top } = page.frame.getBoundingClientRect();
  return { x: x + left, y: y + top };
};

// --- boxes and menus ---

const ticking = (name, isTicked) =>
  action(name, async function (subject, ...given) {
    const options = given.findLast((one) => one && typeof one === 'object' && !Array.isArray(one)) ?? {};
    const values = given[0] === options || given[0] === undefined ? null : [given[0]].flat().map(String);
    this.limit = Infinity;
    const kinds = isTicked ? 'checkbox"], input[type="radio' : 'checkbox';
    const wrong = subject.toArray().find((one) => !one.matches(`input[type="${kinds}"]`));
    if (wrong) stop(`\`cy.${name}()\` can only be called on \`:checkbox\`${isTicked ? ' and `:radio`' : ''}. Your subject contains a: \`${wrong.outerHTML.slice(0, 100)}\``);
    const { ask } = this;
    for (const element of subject.toArray()) {
      if (values && !values.includes(element.value)) continue;
      this.ask = subject.length === 1 ? ask : () => $(element);
      const { element: now, point, target } = await ready(this, options, undefined);
      if (now.checked === isTicked) continue;
      moveTo(options.force ? now : target, point);
      press(options.force ? now : target, point);
      await settle();
    }
    this.ask = ask;
  }, { subject: 'element' });
ticking('check', true);
ticking('uncheck', false);

action('select', async function (subject, wanted, options = {}) {
  this.limit = Infinity;
  if (wanted === undefined || (!['string', 'number'].includes(typeof wanted) && !Array.isArray(wanted))) stop('`cy.select()` must be passed a string, number, or array as its 1st argument. You passed: `' + describeSubject(wanted) + '`');
  if (!subject.is('select')) stop(`\`cy.select()\` can only be called on a \`<select>\`. Your subject is a: \`${subject[0].outerHTML.slice(0, 100)}\``);
  if (subject.length > 1) stop(`\`cy.select()\` can only be called on a single \`<select>\`. Your subject contained ${subject.length} elements.`);
  const all = [wanted].flat();
  if (!subject[0].multiple && Array.isArray(wanted)) stop('`cy.select()` was called with an array of arguments but does not have a `multiple` attribute set.');
  const { element, options: found, point } = await retry(async () => {
    const menu = this.ask()[0];
    const { element: now, point: at } = await ready(this, { ...options, timeout: 0 }, undefined, { mayBeCovered: true });
    if (!options.force && isDisabled(menu)) stop(failure(this, 'this element is currently disabled'));
    const every = [...menu.options];
    const chosen = all.flatMap((one) => {
      if (typeof one === 'number') return every[one] ? [every[one]] : [];
      const byValue = every.filter(({ value }) => value === one);
      if (byValue.length) return byValue;
      const byText = every.filter((option) => tidy(option.textContent) === tidy(one));
      if (byText.length > 1 && !menu.multiple) stop(`\`cy.select()\` matched more than one \`option\` by value or text: \`${one}\``);
      return byText;
    });
    const missed = all.filter((one) => !every.some((option, index) => index === one || option.value === one || tidy(option.textContent) === tidy(String(one))));
    if (missed.length) stop(`\`cy.select()\` failed because it could not find a single \`<option>\` with value, index, or text matching: \`${missed.join(', ')}\``);
    if (!options.force) {
      const off = chosen.find((option) => option.disabled || option.parentElement?.disabled);
      if (off) stop(`\`cy.select()\` failed because this \`<option>\` you are trying to select is currently disabled:\n\n\`${off.outerHTML.slice(0, 100)}\``);
    }
    return { element: now, options: chosen, point: at };
  }, options.timeout ?? setting('defaultCommandTimeout'));
  moveTo(element, point);
  press(element, point);
  const before = [...element.selectedOptions];
  if (element.multiple) for (const option of element.options) option.selected = found.includes(option);
  else {
    const [option] = found;
    press(option, point);
    option.selected = true;
  }
  const isNew = before.length !== element.selectedOptions.length || before.some((option, index) => element.selectedOptions[index] !== option);
  if (isNew || element.multiple) {
    send(element, 'Event', 'input', { cancelable: false, composed: true });
    send(element, 'Event', 'change', { cancelable: false, composed: false });
  }
  await settle();
}, { subject: 'element' });

// --- focus, forms, scrolling and single events ---

action('focus', async function (subject, options = {}) {
  this.limit = Infinity;
  if (subject.length > 1) stop(`\`cy.focus()\` can only be called on a single element. Your subject contained ${subject.length} elements.`);
  if (!isFocusable(subject[0])) stop(`\`cy.focus()\` can only be called on a valid focusable element. Your subject is a: \`${subject[0].outerHTML.slice(0, 100)}\``);
  await retry(() => {
    const [element] = this.ask();
    if (isDisabled(element)) stop(failure(this, `this element is \`disabled\`:\n\n\`${element.outerHTML.slice(0, 100)}\``));
    focusOn(element);
    if (element.ownerDocument.activeElement !== element && element.getRootNode().activeElement !== element && !['body', 'html'].includes(nameOf(element))) stop(failure(this, 'this element cannot have the focus'));
  }, options.timeout ?? setting('defaultCommandTimeout'));
  await settle();
}, { subject: ['element', 'window', 'document'] });

action('blur', async function (subject, options = {}) {
  this.limit = Infinity;
  if (subject.length > 1) stop(`\`cy.blur()\` can only be called on a single element. Your subject contained ${subject.length} elements.`);
  const [element] = subject;
  const { activeElement } = element.getRootNode();
  if (activeElement !== element && !options.force) {
    stop(activeElement && nameOf(activeElement) !== 'body'
      ? `\`cy.blur()\` can only be called on the focused element. Currently the focused element is a: \`${activeElement.outerHTML.slice(0, 100)}\``
      : '`cy.blur()` can only be called when there is a currently focused element.');
  }
  if (activeElement === element) element.blur();
  else {
    send(element, 'FocusEvent', 'blur', { bubbles: false, cancelable: false });
    send(element, 'FocusEvent', 'focusout', { cancelable: false });
  }
  await settle();
}, { subject: ['element', 'window', 'document'] });

action('submit', async function (subject) {
  this.limit = Infinity;
  if (!subject.is('form')) stop(`\`cy.submit()\` can only be called on a \`<form>\`. Your subject contains a: \`${subject[0].outerHTML.slice(0, 100)}\``);
  if (subject.length > 1) stop(`\`cy.submit()\` can only be called on a single \`form\`. Your subject contained ${subject.length} form elements.`);
  const [form] = subject;
  const { isPrevented } = send(form, 'SubmitEvent', 'submit', { composed: false });
  if (!isPrevented) form.ownerDocument.defaultView.HTMLFormElement.prototype.submit.call(form);
  await settle();
}, { subject: 'element' });

const KINDS_OF_EVENTS = [
  [/^(click|dblclick|mouse|contextmenu|auxclick)/, 'MouseEvent'], [/^(pointer|gotpointer|lostpointer)/, 'PointerEvent'], [/^key/, 'KeyboardEvent'], [/^touch/, 'TouchEvent'], [/^wheel$/, 'WheelEvent'],
  [/^(drag|drop)/, 'DragEvent'], [/^(focus|blur)/, 'FocusEvent'], [/^(input|beforeinput)$/, 'InputEvent'], [/^composition/, 'CompositionEvent'], [/^(animation)/, 'AnimationEvent'], [/^transition/, 'TransitionEvent'],
  [/^(paste|copy|cut)$/, 'ClipboardEvent'], [/^storage$/, 'StorageEvent'], [/^submit$/, 'SubmitEvent'], [/^popstate$/, 'PopStateEvent'], [/^hashchange$/, 'HashChangeEvent'],
];
action('trigger', async function (subject, type, ...given) {
  const [place, options] = placed(given);
  this.limit = Infinity;
  if (typeof type !== 'string') stop('`cy.trigger()` must be passed a non-empty string as its 1st argument. You passed: `' + describeSubject(type) + '`.');
  if (type === '') stop('`cy.trigger()` cannot be called on an empty string.');
  const { bubbles = true, cancelable = true, eventConstructor, animationDistanceThreshold, force, log, multiple, scrollBehavior, timeout, waitForAnimations, position, x, y, ...more } = options;
  void animationDistanceThreshold, log, scrollBehavior, timeout, waitForAnimations, position, x, y;
  const isPlain = isWindow(subject) || isDocument(subject) || isWindow(subject?.[0]) || isDocument(subject?.[0]);
  const fire = (target, point) => {
    const win = isWindow(target) ? target : (target.defaultView ?? target.ownerDocument.defaultView);
    const kind = eventConstructor ?? KINDS_OF_EVENTS.find(([names]) => names.test(type))?.[1] ?? 'Event';
    if (typeof win[kind] !== 'function') stop(`Timed out retrying: The \`${kind}\` constructor is not available in your application.`);
    const where = point && { clientX: point.x, clientY: point.y, screenX: point.x, screenY: point.y, pageX: point.x + win.scrollX, pageY: point.y + win.scrollY };
    const init = { bubbles, cancelable, composed: true, ...(kind !== 'Event' && { detail: 0, view: win }), ...where, ...more };
    let event;
    try {
      event = new win[kind](type, init);
    } catch {
      event = new win[kind](type, { bubbles, cancelable, composed: true });
    }
    // What a constructor does not take is written on the event.
    for (const [name, value] of Object.entries({ ...where, ...more })) {
      if (event[name] === value) continue;
      try {
        Object.defineProperty(event, name, { value, enumerable: true, configurable: true });
      } catch {
        // It stays as it is.
      }
    }
    target.dispatchEvent(event);
  };
  if (isPlain) fire(isJQuery(subject) ? subject[0] : subject);
  else {
    await eachOf(this, { multiple }, async (one) => {
      const { ask } = this;
      this.ask = one;
      const { element, point, target } = await ready(this, { ...options, force }, place);
      fire(force ? element : place || isInside(target, element) ? (force ? element : target) : element, point);
      this.ask = ask;
    });
  }
  await settle();
}, { subject: ['element', 'window', 'document'] });

const scrolledBy = (value, whole, seen) => {
  if (typeof value === 'number') return value;
  const [, number, unit] = /^(-?[\d.]+)(px|%)?$/.exec(String(value)) ?? [];
  if (number === undefined) return stop(`\`cy.scrollTo()\` must be called with a valid \`position\`. It can be a string, number or object.\n\nYour position was: \`${value}\``);
  return unit === '%' ? ((whole - seen) * Number(number)) / 100 : Number(number);
};
const scrollSlowly = (target, { left, top }, options) =>
  new Promise((resolve) => {
    const from = isWindow(target) ? { left: target.scrollX, top: target.scrollY } : { left: target.scrollLeft, top: target.scrollTop };
    const { duration = 0 } = options;
    const go = (part) => target.scrollTo({ left: from.left + (left - from.left) * part, top: from.top + (top - from.top) * part, behavior: 'instant' });
    if (!duration) {
      go(1);
      return resolve();
    }
    const begin = pristine.now();
    const step = () => {
      const part = Math.min(1, (pristine.now() - begin) / duration);
      go(options.easing === 'linear' ? part : 0.5 - Math.cos(part * Math.PI) / 2);
      if (part < 1) requestAnimationFrame(step);
      else resolve();
    };
    step();
  });

action('scrollTo', async function (subject, first, second, third) {
  this.limit = Infinity;
  const options = [first, second, third].findLast((one) => one && typeof one === 'object') ?? {};
  let [across, down] = [first, second].map((one) => (typeof one === 'object' ? undefined : one));
  if (across === undefined) stop('`cy.scrollTo()` must be called with a valid `position`. It can be a string, number or object.');
  const hasSubject = isDefined(subject) && !(this.isFirst);
  const [found] = hasSubject ? (isJQuery(subject) ? subject.toArray() : [subject]) : [page.window];
  if (hasSubject && isJQuery(subject) && subject.length > 1) stop(`\`cy.scrollTo()\` can only be used to scroll 1 element, you tried to scroll ${subject.length} elements.`);
  const isWhole = isWindow(found) || isDocument(found) || ['html', 'body'].includes(nameOf(found));
  const target = isWhole ? page.window : found;
  const box = isWhole ? page.document.scrollingElement : target;
  const sizes = () => ({ wide: box.scrollWidth, high: box.scrollHeight, across: isWhole ? page.window.innerWidth : box.clientWidth, down: isWhole ? page.window.innerHeight : box.clientHeight });
  if (options.ensureScrollable !== false && !options.force) {
    await retry(() => {
      const { wide, high, across: seenAcross, down: seenDown } = sizes();
      if (isWhole ? wide <= seenAcross && high <= seenDown : !isScrollable(target)) stop(failure(this, `this element is not scrollable:\n\n\`${isWhole ? '<window>' : describeElement(target)}\`\n\nMake sure you're targeting the correct element`).replace('{force: true}', '{ensureScrollable: false}'));
    }, options.timeout ?? setting('defaultCommandTimeout'));
  }
  const now = sizes();
  const current = isWhole ? { left: page.window.scrollX, top: page.window.scrollY } : { left: target.scrollLeft, top: target.scrollTop };
  let left;
  let top;
  if (across in POSITIONS && typeof across === 'string') {
    const [partAcross, partDown] = POSITIONS[across];
    left = ['top', 'bottom'].includes(across) && false ? current.left : (now.wide - now.across) * (across === 'top' || across === 'bottom' ? 0.5 : partAcross);
    top = (now.high - now.down) * (across === 'left' || across === 'right' ? 0.5 : partDown);
  } else {
    down ??= 0;
    left = scrolledBy(across, now.wide, now.across);
    top = scrolledBy(down, now.high, now.down);
  }
  await scrollSlowly(target, { left, top }, options);
  await settle();
}, { subject: ['optional', 'element', 'window'] });

action('scrollIntoView', async function (subject, options = {}) {
  this.limit = Infinity;
  if (typeof options !== 'object') stop(`\`cy.scrollIntoView()\` can only be called with an \`options\` object. Your argument was: \`${options}\``);
  if (subject.length > 1) stop(`\`cy.scrollIntoView()\` can only be used to scroll to 1 element, you tried to scroll to ${subject.length} elements.`);
  const [element] = subject;
  element.scrollIntoView({ block: 'start', inline: 'nearest', behavior: 'instant' });
  const { offset } = options;
  if (offset) element.ownerDocument.defaultView.scrollBy({ left: offset.left ?? 0, top: offset.top ?? 0, behavior: 'instant' });
  if (options.duration) await wait(options.duration);
  await settle();
}, { subject: ['element', 'window', 'document'].slice(0, 1) });

// --- files ---

const toFile = async (command, given) => {
  const win = page.window;
  const isBare = typeof given === 'string' || isBytes(given);
  const { contents, fileName, mimeType, lastModified = Date.now() } = isBare ? { contents: given } : (given ?? {});
  if (!isDefined(contents)) stop(`\`cy.selectFile()\` must be passed an object with a non-null \`contents\` property as its 1st argument.`);
  let data = contents;
  let name = fileName;
  if (typeof contents === 'string' && contents.startsWith('@')) {
    const alias = aliasNamed(contents.slice(1));
    data = alias.value ?? subjectOf(alias.chain);
    name ??= alias.fileName;
  } else if (typeof contents === 'string') {
    const read = await call('readFile', { path: contents, encoding: null, for: 'selectFile' }).catch((error) => stop(`\`cy.selectFile("${contents}")\` failed because the file does not exist at the following path:\n\n\`${error.path ?? contents}\``));
    data = bytesOf(read.bytes);
    name ??= contents.split(/[\\/]/).at(-1);
  }
  if (!isBytes(data)) data = typeof data === 'string' ? data : JSON.stringify(data);
  const type = mimeType ?? typeByName(name ?? '');
  const parts = isBytes(data) ? [new win.Uint8Array(data)] : [data];
  return new win.File(parts, name ?? '', { type, lastModified });
};
const isBytes = (value) => ArrayBuffer.isView(value) || Object.prototype.toString.call(value) === '[object ArrayBuffer]' || Object.prototype.toString.call(value) === '[object Uint8Array]';
const TYPES = { txt: 'text/plain', csv: 'text/csv', html: 'text/html', htm: 'text/html', css: 'text/css', js: 'text/javascript', json: 'application/json', xml: 'text/xml', pdf: 'application/pdf', zip: 'application/zip', png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', svg: 'image/svg+xml', webp: 'image/webp', ico: 'image/vnd.microsoft.icon', mp4: 'video/mp4', webm: 'video/webm', mp3: 'audio/mpeg', wav: 'audio/wav', md: 'text/markdown', yaml: 'text/yaml', yml: 'text/yaml', xlsx: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet', xls: 'application/vnd.ms-excel', docx: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document', doc: 'application/msword', gz: 'application/gzip', tar: 'application/x-tar', woff: 'font/woff', woff2: 'font/woff2', ttf: 'font/ttf' };
const typeByName = (name) => TYPES[name.split('.').at(-1).toLowerCase()] ?? '';

action('selectFile', async function (subject, files, options = {}) {
  this.limit = Infinity;
  const { action: how = 'select' } = options;
  if (!['select', 'drag-drop'].includes(how)) stop(`\`cy.selectFile()\` \`action\` can only be \`select\` or \`drag-drop\`. You passed: \`${how}\`.`);
  if (subject.length > 1) stop(`\`cy.selectFile()\` can only be called on a single element. Your subject contained ${subject.length} elements.`);
  const made = await Promise.all([files].flat().map((one) => toFile(this, one)));
  const { element: found, point } = await ready(this, options, undefined);
  const win = page.window;
  const transfer = new win.DataTransfer();
  for (const file of made) transfer.items.add(file);
  if (how === 'select') {
    const input = found.matches('input') ? found : (found.closest('label')?.control ?? found);
    if (!input.matches('input[type="file"]')) stop(`\`cy.selectFile()\` can only be called on an \`<input type="file">\` or a \`<label for="fileInput">\` pointing to or containing one. Your subject is: \`${found.outerHTML.slice(0, 100)}\`.`);
    if (made.length > 1 && !input.multiple) stop(`\`cy.selectFile()\` can only be called with multiple files when the element has the \`multiple\` attribute.`);
    input.files = transfer.files;
    send(input, 'Event', 'input', { cancelable: false });
    send(input, 'Event', 'change', { cancelable: false, composed: false });
  } else {
    const init = { ...mouseInit(point), dataTransfer: transfer };
    for (const type of ['drag', 'dragenter', 'dragover', 'drop']) send(found, 'DragEvent', type, init);
  }
  await settle();
}, { subject: 'element' });
