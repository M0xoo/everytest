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
  return { event, isPrevented: !dispatched(element, event) };
};

const sayMoved = (element, type, bubbling) => {
  const view = element.ownerDocument.defaultView;
  element.dispatchEvent(new FocusEvent(type, { view }));
  element.dispatchEvent(new FocusEvent(bubbling, { view, bubbles: true }));
};
/** Cypress moves the focus to what is disabled too, if it has a tabindex. The browser does not, so nothing has it then. */
const takesFocus = (element) => isFocusable(element) && !['body', 'html'].includes(nameOf(element)) && (!isDisabled(element) || element.matches('[tabindex], [contenteditable]'));
/** A window that does not have the focus gets no events when it moves. Cypress sends them itself then, also when the page moves it. */
const sayFocus = (win) => {
  const { document: doc } = win;
  doc.hasFocus = () => true;
  const hears = (element, type, act) => {
    let isHeard = false;
    const hear = () => {
      isHeard = true;
    };
    element.addEventListener(type, hear, { capture: true });
    act();
    element.removeEventListener(type, hear, { capture: true });
    return isHeard;
  };
  const focused = () => (activeOf(doc) === doc.body ? null : activeOf(doc));
  for (const { prototype } of [win.HTMLElement, win.SVGElement]) {
    const { focus, blur } = prototype;
    prototype.blur = function () {
      const isIt = focused() === this;
      if (isIt) leave(this);
      if (!hears(this, 'blur', () => blur.call(this)) && isIt) sayMoved(this, 'blur', 'focusout');
    };
    prototype.focus = function (...options) {
      const before = focused();
      if (before && before !== this && takesFocus(this) && isVisible(this)) leave(before);
      if (hears(this, 'focus', () => focus.apply(this, options)) || before === this) return;
      if (focused() !== this) {
        if (!takesFocus(this) || !isVisible(this)) return;
        if (before && focused() !== before) sayMoved(before, 'blur', 'focusout');
        else before?.blur();
      } else if (before) sayMoved(before, 'blur', 'focusout');
      sayMoved(this, 'focus', 'focusin');
    };
  }
};

const failure = (command, why, force = '`{force: true}`') => `\`cy.${command.name}()\` failed because ${why}\n\nFix this problem, or use ${force} to disable error checking.`;
/** An element as it is written, without most of what is in it. */
const shortHtml = (element) => {
  const { outerHTML: html, innerHTML: inside } = element;
  return inside.length > 50 || element.children.length ? html.replace(inside, '...') : html;
};

/** A fieldset around it that is disabled does not count. */
const isDisabled = (element) => element.matches(':disabled') && element.disabled === true;

const scrollInto = (element, behavior) => {
  if (behavior === false) return;
  const block = { top: 'start', bottom: 'end', center: 'center', nearest: 'nearest' }[behavior] ?? 'start';
  element.scrollIntoView({ block, inline: 'nearest', behavior: 'instant' });
};

/** Whether an element is where it was a frame ago, or 20 ms where frames take longer, as Cypress has it. Scripts move elements too, which only shows by looking twice. */
const standsStill = async (element) => {
  const animations = element.ownerDocument.getAnimations().filter(({ playState, effect }) => playState === 'running' && effect?.target?.contains(element));
  // What never ends is not waited for.
  if (animations.some(({ effect }) => effect.getComputedTiming().endTime === Infinity)) return true;
  // An animation stands at its beginning in its first frame.
  for (let frames = animations.length ? 2 : 1; frames; frames--) {
    const before = element.getBoundingClientRect();
    await Promise.race([page.nextFrame(), wait(20)]);
    const after = element.getBoundingClientRect();
    if (Math.hypot(after.left - before.left, after.top - before.top) > (setting('animationDistanceThreshold') ?? 5)) return false;
  }
  return true;
};

/**
 * Waits until something can be done to the element at a point of it, and answers both. Every look asks for the element anew.
 */
const ready = async (command, options, place, { mayBeReadonly = true, mayBeCovered = false, isScrolled = true } = {}) => {
  const timeout = options.timeout ?? setting('defaultCommandTimeout');
  command.set('timeout', timeout);
  const force = options.force ?? false;
  const found = (about) => (tellLater(command, { point: about.point }), about);
  return retry(async () => {
    const subject = command.ask();
    const element = isJQuery(subject) ? subject[0] : subject;
    const shown = describeElement(element);
    if (force) return found({ element, subject, point: pointIn(element, place), target: element });
    if (isScrolled) scrollInto(element, options.scrollBehavior ?? setting('scrollBehavior'));
    const style = styleOf(element);
    if (whyHidden(element, { checksOpacity: false })) stop(failure(command, `this element is not visible:\n\n\`${shortHtml(element)}\`\n\n${hiddenBecause(element)}`));
    if (isDisabled(element)) stop(failure(command, `this element is \`disabled\`:\n\n\`${shortHtml(element)}\``));
    if (style.pointerEvents === 'none' && !mayBeCovered) {
      let holder = element;
      while (parentOf(holder) && styleOf(parentOf(holder)).pointerEvents === 'none') holder = parentOf(holder);
      stop(failure(command, `this element:\n\n\`${shortHtml(element)}\`\n\nhas CSS \`pointer-events: none\`${holder === element ? '' : `, inherited from this element:\n\n\`${shortHtml(holder)}\``}\n\n\`pointer-events: none\` prevents user mouse interaction.`, '{force: true}'));
    }
    if (!mayBeReadonly && element.readOnly && element.matches('input, textarea')) stop(failure(command, `this element is readonly:\n\n\`${shortHtml(element)}\``));
    if ((options.waitForAnimations ?? setting('waitForAnimations')) !== false && !(await standsStill(element))) {
      stop(`\`cy.${command.name}()\` could not be issued because this element is currently animating:\n\n\`${shown}\`\n\nYou can fix this problem by:\n  - Passing \`{force: true}\` which disables all error checking\n  - Passing \`{waitForAnimations: false}\` which disables waiting on animations\n  - Passing \`{animationDistanceThreshold: 20}\` which decreases the sensitivity`);
    }
    const point = pointIn(element, place);
    if (mayBeCovered) return found({ element, subject, point, target: element });
    const target = uncovered(command, element, place, options);
    return found({ element, subject, point: pointIn(element, place), target });
  }, timeout);
};

const hiddenBecause = (element, shown = describeElement(element)) => {
  if (isModern()) {
    const { display, visibility, opacity, contentVisibility } = styleOf(element);
    return `This element \`${shown}\` is not visible per \`Element.checkVisibility()\`. Computed: \`display: ${display}\`, \`visibility: ${visibility}\`, \`opacity: ${opacity}\`, \`content-visibility: ${contentVisibility}\`.`;
  }
  const { width, height } = element.getBoundingClientRect();
  for (let one = element; one; one = parentOf(one)) {
    const { display, visibility } = styleOf(one);
    const whose = one === element ? 'it has' : `its parent \`${describeElement(one)}\` has`;
    if (display === 'none') return `This element \`${shown}\` is not visible because ${whose} CSS property: \`display: none\``;
    if (visibility === 'hidden' || visibility === 'collapse') return `This element \`${shown}\` is not visible because ${whose} CSS property: \`visibility: ${visibility}\``;
  }
  if (!width || !height) return `This element \`${shown}\` is not visible because it has an effective width and height of: \`${Math.round(width)} x ${Math.round(height)}\` pixels.`;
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
    // Past what stays where it is when the page, or a box in it, moves.
    const { height } = fixed.getBoundingClientRect();
    const boxes = [doc.defaultView, ...above(parentOf(element)).filter((one) => one !== doc.scrollingElement && isScrollable(one))];
    const hasMoved = boxes.some((box) => {
      const topOf = () => box.scrollY ?? box.scrollTop;
      const before = topOf();
      box.scrollBy({ top: -Math.max(height, 1), behavior: 'instant' });
      return topOf() !== before;
    });
    if (!hasMoved) break;
    over = look();
  }
  if (isOwn(over)) return over;
  if (!over) stop(failure(command, `the center of this element is hidden from view:\n\n\`${shortHtml(element)}\``));
  return stop(failure(command, `this element:\n\n\`${shortHtml(element)}\`\n\nis being covered by another element:\n\n\`${shortHtml(over)}\``, '{force: true}'));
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
  /** Where it was moved to last. */
  at: null,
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
  const isThere = last === element && mouse.at.x === point.x && mouse.at.y === point.y;
  Object.assign(mouse, { over: element, at: point });
  if (isThere) return;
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

/** Answers whether it got it. */
const focusOn = (element) => {
  const doc = element.ownerDocument;
  const { activeElement } = doc;
  if (activeElement === element) return true;
  leave(activeElement);
  let isHeard = false;
  const hear = () => {
    isHeard = true;
  };
  element.addEventListener('focus', hear, { capture: true, once: true });
  element.focus({ preventScroll: true });
  element.removeEventListener('focus', hear, { capture: true });
  return isHeard;
};
/** What cannot have the focus, as something that is hidden by then, is told that it got it. */
const focusOrSay = (element) => {
  const { activeElement, body } = element.ownerDocument;
  if (focusOn(element)) return;
  if (activeElement !== body) activeElement?.blur();
  sayMoved(element, 'focus', 'focusin');
};
const focusableFrom = (element) => {
  for (let one = element; one; one = parentOf(one)) if (takesFocus(one)) return one;
  return element.ownerDocument.body;
};

/** One press and release. `button` 2 asks for the menu. What opens under the pointer meanwhile gets the rest, unless the press is forced. */
const press = (element, point, { button = 0, detail = 1, keys = {}, isForced = false, onFocus } = {}) => {
  const buttons = button === 2 ? 2 : 1;
  const init = mouseInit(point, { button, detail, ...keys });
  const follow = () => {
    const under = isForced && isAttached(element) ? element : (elementAt(element, point) ?? element);
    if (under !== mouse.over) moveTo(under, point, keys);
    return under;
  };
  const disabled = isDisabled(element);
  const { activeElement: had } = element.ownerDocument;
  const pointerDown = send(element, 'PointerEvent', 'pointerdown', { ...init, ...POINTER, buttons, pressure: 0.5, detail: 0 });
  let hasFocus = false;
  if (!pointerDown.isPrevented) {
    // What is disabled hears nothing of the mouse, but the focus still moves.
    const isPrevented = !disabled && send(element, 'MouseEvent', 'mousedown', { ...init, buttons }).isPrevented;
    if (!isPrevented && isAttached(element)) {
      const focusable = focusableFrom(element);
      const { activeElement } = focusable.ownerDocument;
      if (['body', 'html'].includes(nameOf(focusable))) {
        leave(activeElement);
        activeElement?.blur?.();
      } else {
        // It is said again when the page gave it the focus for this press.
        if (activeElement === focusable && had !== focusable) sayMoved(focusable, 'focus', 'focusin');
        focusOrSay(focusable);
      }
      hasFocus = true;
      placeCaret(element, activeElement);
    }
  }
  onFocus?.(hasFocus);
  const still = button === 2 && !isVersion(16) ? buttons : 0;
  const release = follow();
  if (button === 2) send(release, 'MouseEvent', 'contextmenu', { ...init, buttons, detail: 0 });
  send(release, 'PointerEvent', 'pointerup', { ...init, ...POINTER, buttons: still, detail: 0 });
  if (!pointerDown.isPrevented && !isDisabled(release)) send(release, 'MouseEvent', 'mouseup', { ...init, buttons: still });
  follow();
  if (button === 2 || !isAttached(element) || !isAttached(release)) return;
  // A click is for what holds both ends of the press.
  let clicked = element;
  while (clicked && !isInside(release, clicked)) clicked = parentOf(clicked);
  // What its own press disabled hears no click.
  if (!clicked || (!disabled && isDisabled(clicked))) return;
  const click = eventOf(clicked.ownerDocument.defaultView, 'MouseEvent', 'click', { ...init, buttons: 0, detail: 0 });
  // The browser does not see this, and sends the field of a label a click with 0.
  Object.defineProperty(click, 'detail', { value: detail });
  dispatched(clicked, click);
};
/** A press puts the caret at the end, as nothing says between which letters it was. */
const placeCaret = (element, before) => {
  const host = editableHost(element);
  if (host) {
    const selection = element.ownerDocument.getSelection();
    if (before !== host || !selection.rangeCount || !host.contains(selection.anchorNode)) {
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
    const list = isJQuery(this.subject) && ['option', 'select'].find((one) => this.subject.is(one));
    if (list) stop(`\`cy.${name}()\` cannot be called on ${list === 'option' ? 'an' : 'a'} \`<${list}>\` element. Use \`cy.select()\` command instead to change the value.`);
    await eachOf(this, options, async (one) => {
      this.ask = one;
      const { target, element, point } = await ready(this, options, place);
      moveTo(options.force ? element : target, point, KEYS_HELD(options));
      doIt(options.force ? element : (elementAt(element, point) ?? target), point, { keys: KEYS_HELD(options), isForced: Boolean(options.force) });
      await settle();
    });
    this.ask = ask;
  }, { subject: 'element', checksLater: true });
clicking('click', press);
clicking('dblclick', (element, point, how) => {
  press(element, point, { ...how, detail: 1 });
  const second = how.isForced ? element : (elementAt(element, point) ?? element);
  press(second, point, { ...how, detail: 2 });
  if (!isDisabled(second)) send(second, 'MouseEvent', 'dblclick', mouseInit(point, { detail: 2, button: 0, buttons: 0, ...how.keys }));
});
clicking('rightclick', (element, point, how) => press(element, point, { ...how, button: 2 }));

action('hover', async function (_, ...given) {
  if (!isVersion(16)) stop('`cy.hover()` is not currently supported.\n\nHowever there is usually a workaround.');
  const [place, options] = placed(given);
  this.limit = Infinity;
  const { target, point } = await ready(this, options, place);
  await call('hover', pageToWindow(point));
  Object.assign(mouse, { over: target, at: point });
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
    if (wrong) stop(`\`cy.${name}()\` can only be called on \`:checkbox\`${isTicked ? ' and `:radio`' : ''}. Your subject ${subject.length > 1 ? 'contains' : 'is'} a: \`${shortHtml(wrong)}\``);
    const { ask } = this;
    const wanted = subject.toArray().filter((element) => !values || values.includes(element.value));
    // Those that were left alone are no longer spoken of.
    if (wanted.length < subject.length) this.keeps = $(wanted);
    for (const element of wanted) {
      this.ask = subject.length === 1 ? ask : () => $(element);
      const { element: now, point, target } = await ready(this, options, undefined);
      if (now.checked === isTicked) continue;
      moveTo(options.force ? now : target, point);
      press(options.force ? now : target, point, { isForced: Boolean(options.force) });
      await settle();
    }
    this.ask = ask;
  }, { subject: 'element' });
ticking('check', true);
ticking('uncheck', false);

action('select', async function (subject, wanted, options = {}) {
  this.limit = Infinity;
  if (wanted === undefined || (!['string', 'number'].includes(typeof wanted) && !Array.isArray(wanted))) stop('`cy.select()` must be passed a string, number, or array as its 1st argument. You passed: `' + describeSubject(wanted) + '`');
  if (!subject.is('select')) stop(`\`cy.select()\` can only be called on a \`<select>\`. Your subject is a: \`${shortHtml(subject[0])}\``);
  if (subject.length > 1) stop(`\`cy.select()\` can only be called on a single \`<select>\`. Your subject contained ${subject.length} elements.`);
  const all = [wanted].flat();
  if (!subject[0].multiple && all.length > 1) stop('`cy.select()` was called with an array of arguments but does not have a `multiple` attribute set.');
  const { element, options: found, point } = await retry(async () => {
    const menu = this.ask()[0];
    const { element: now, point: at } = await ready(this, { ...options, timeout: 0 }, undefined, { mayBeCovered: true });
    if (!options.force && isDisabled(menu)) stop(failure(this, 'this element is currently disabled'));
    const every = [...menu.options];
    // Texts count only where no value fits.
    let chosen = every.filter((option, index) => all.includes(index) || all.includes(option.value));
    if (!chosen.length) chosen = every.filter((option) => all.includes(option.textContent.replaceAll('\u00a0', ' ').trim()));
    if (chosen.length > 1 && !menu.multiple) stop(`\`cy.select()\` matched more than one \`option\` by value, index, or text: \`${all.join(', ')}\``);
    if (!chosen.length && all.length) stop(`\`cy.select()\` failed because it could not find a single \`<option>\` with value, index, or text matching: \`${all.join(', ')}\``);
    if (!options.force) {
      const off = chosen.find((option) => option.disabled || option.parentElement?.disabled);
      if (off) stop(`\`cy.select()\` failed because this \`<option>\` you are trying to select is currently disabled:\n\n\`${shortHtml(off)}\``);
    }
    return { element: now, options: chosen, point: at };
  }, options.timeout ?? setting('defaultCommandTimeout'));
  moveTo(element, point);
  press(element, point, { isForced: true });
  const before = [...element.selectedOptions];
  if (element.multiple) for (const option of element.options) option.selected = found.includes(option);
  else {
    const [option] = found;
    press(element, point, { isForced: true });
    if (option) option.selected = true;
    else element.selectedIndex = -1;
  }
  const isNew = before.length !== element.selectedOptions.length || before.some((option, index) => element.selectedOptions[index] !== option);
  if (isNew || element.multiple) {
    send(element, 'Event', 'input', { cancelable: false, composed: true });
    send(element, 'Event', 'change', { cancelable: false, composed: false });
  }
  await settle();
}, { subject: 'element' });

// --- focus, forms, scrolling and single events ---

action('focus', async function (subject) {
  this.limit = Infinity;
  if (subject.length > 1) stop(`\`cy.focus()\` can only be called on a single element. Your subject contained ${subject.length} elements.`);
  const [element] = subject;
  const isWhole = ['body', 'html'].includes(nameOf(element));
  const isOff = () => element.matches(':is(input, button, select, textarea)[disabled]:not([tabindex], [contenteditable])');
  // The page may be about to change this, and Cypress would have come later.
  if (isOff()) await wait(pace());
  if (!isFocusable(element) || isOff()) stop(`\`cy.focus()\` can only be called on a valid focusable element. Your subject is a: \`${shortHtml(element)}\``);
  const isThere = element.getRootNode().activeElement === element;
  if (isWhole) focusOn(element);
  else focusOrSay(element);
  // It is said again of what has the focus already.
  if (isThere) {
    leave(element);
    sayMoved(element, 'focus', 'focusin');
  }
  await settle();
}, { subject: ['element', 'window'] });

action('blur', async function (subject, options = {}) {
  this.limit = Infinity;
  if (subject.length > 1) stop(`\`cy.blur()\` can only be called on a single element. Your subject contained ${subject.length} elements.`);
  const [element] = subject;
  const { activeElement } = element.getRootNode();
  if (activeElement !== element && !options.force) {
    stop(activeElement && nameOf(activeElement) !== 'body'
      ? `\`cy.blur()\` can only be called on the focused element. Currently the focused element is a: \`${shortHtml(activeElement)}\``
      : '`cy.blur()` can only be called when there is a currently focused element.');
  }
  if (activeElement === element) {
    leave(element);
    element.blur();
  } else {
    send(element, 'FocusEvent', 'blur', { bubbles: false, cancelable: false });
    send(element, 'FocusEvent', 'focusout', { cancelable: false });
  }
  await settle();
}, { subject: ['element', 'window'] });

action('submit', async function (subject) {
  this.limit = Infinity;
  if (!subject.is('form')) stop(`\`cy.submit()\` can only be called on a \`<form>\`. Your subject is a: \`${shortHtml(subject[0])}\``);
  if (subject.length > 1) stop(`\`cy.submit()\` can only be called on a single \`form\`. Your subject contained ${subject.length} form elements.`);
  const [form] = subject;
  const { isPrevented } = send(form, 'SubmitEvent', 'submit', { composed: false });
  if (!isPrevented) form.ownerDocument.defaultView.HTMLFormElement.prototype.submit.call(form);
  await settle();
}, { subject: 'element' });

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
    const kind = eventConstructor ?? 'Event';
    if (typeof win[kind] !== 'function') stop(`Timed out retrying: The \`${kind}\` constructor is not available in your application.`);
    const where = point && { clientX: point.x, clientY: point.y, screenX: point.x, screenY: point.y, pageX: point.x + win.scrollX, pageY: point.y + win.scrollY };
    tellLater(this, { event: { bubbles, cancelable, ...where, ...more } });
    const init = { bubbles, cancelable, ...(kind !== 'Event' && { view: win }), ...where, ...more };
    let event;
    try {
      event = new win[kind](type, init);
    } catch {
      event = new win[kind](type, { bubbles, cancelable });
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
    const go = (part) => target.scrollTo({ left: Math.round(from.left + (left - from.left) * part), top: Math.round(from.top + (top - from.top) * part), behavior: 'instant' });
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
  /** What it reckons the way with: before 16 a box counts without its padding, and as if its bars took no room. */
  const reckoned = () => {
    if (isWhole) {
      const { documentElement: root, body } = page.document;
      const most = (name) => Math.max(root[name], body?.[name] ?? 0);
      const least = (name) => Math.min(root[name], body?.[name] ?? Infinity);
      return { wide: most('scrollWidth'), high: most('scrollHeight'), across: least('clientWidth'), down: least('clientHeight') };
    }
    if (isVersion(16)) return sizes();
    const style = styleOf(box);
    const within = (whole, ...sides) => sides.reduce((rest, side) => rest - Number.parseFloat(style[`padding${side}`]) - Number.parseFloat(style[`border${side}Width`]), whole);
    return { ...sizes(), across: within(box.offsetWidth, 'Left', 'Right'), down: within(box.offsetHeight, 'Top', 'Bottom') };
  };
  if (options.ensureScrollable !== false && !options.force) {
    await retry(() => {
      const { wide, high, across: seenAcross, down: seenDown } = sizes();
      if (isWhole ? wide <= seenAcross && high <= seenDown : !isScrollable(target)) stop(failure(this, `this element is not scrollable:\n\n\`${isWhole ? '<window>' : shortHtml(target)}\`\n\nMake sure you're targeting the correct element or use \`{ensureScrollable: false}\` to disable the scrollable check.`).replace(/\n\nFix this problem.*$/, ''));
    }, options.timeout ?? setting('defaultCommandTimeout'));
  }
  const now = reckoned();
  let left;
  let top;
  if (across in POSITIONS && typeof across === 'string') {
    const [partAcross, partDown] = POSITIONS[across];
    left = (now.wide - now.across) * (across === 'top' || across === 'bottom' ? 0.5 : partAcross);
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
}, { subject: 'element' });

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
    const read = await call('readFile', { path: contents, encoding: null, isGiven: true });
    if (read.isMissing) stop(`\`cy.selectFile("${contents}")\` failed because the file does not exist at the following path:\n\n\`${read.path}\``);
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
    if (!input.matches('input[type="file"]')) stop(`\`cy.selectFile()\` can only be called on an \`<input type="file">\` or a \`<label for="fileInput">\` pointing to or containing one. Your subject is: \`${shortHtml(found)}\`.`);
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
