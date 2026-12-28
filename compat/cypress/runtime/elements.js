// What is known about elements: what they are called, whether they are seen, and whether they can be touched.

const $ = window.jQuery;
/** jQuery that looks at the page, not at the tests. */
const isJQuery = (value) => Boolean(value?.jquery && typeof value.toArray === 'function');
const isElement = (value) => value?.nodeType === 1;
const isElements = (value) => (isJQuery(value) ? value.length > 0 && value.toArray().every(isElement) : isElement(value));
const isDocument = (value) => value?.nodeType === 9;
const isWindow = (value) => {
  try {
    return Boolean(value) && value.window === value;
  } catch {
    return false;
  }
};
const isAttached = (element) => {
  if (isDocument(element)) return Boolean(element.defaultView);
  return Boolean(element?.isConnected && element.ownerDocument?.defaultView);
};
const nameOf = (element) => element.localName ?? element.nodeName.toLowerCase();

/** `<p#id.class>`, as Cypress writes elements. */
const describeElement = (element) => {
  if (isDocument(element)) return '<document>';
  if (isWindow(element)) return '<window>';
  if (!isElement(element)) return String(element);
  const id = element.id ? `#${element.id}` : '';
  const classes = typeof element.className === 'string' && element.className.trim() ? `.${element.className.trim().split(/\s+/).join('.')}` : '';
  if (id || classes) return `<${nameOf(element)}${id}${classes}>`;
  return `<${nameOf(element)}>`;
};
const describeElements = (value) => {
  const all = isJQuery(value) ? value.toArray() : [value].flat();
  if (all.length <= 1) return all.map(describeElement).join('');
  return `[ ${describeElement(all[0])}, ${all.length - 1} more... ]`;
};

const styleOf = (element) => element.ownerDocument.defaultView.getComputedStyle(element);
const parentOf = (element) => element.assignedSlot ?? element.parentElement ?? element.getRootNode()?.host ?? null;

/** Why an element is not seen, or nothing if it is. */
const whyHidden = (element, { checksOpacity = true } = {}) => {
  if (!isAttached(element)) return 'detached';
  const name = nameOf(element);
  if (name === 'body' || name === 'html') return null;
  if (name === 'option' || name === 'optgroup') {
    const menu = element.closest('select');
    return menu ? whyHidden(menu, { checksOpacity }) : null;
  }
  const { width, height } = element.getBoundingClientRect();
  return (setting('visibilityStrategy') ?? (isVersion(16) ? 'modern' : 'legacy')) === 'modern'
    ? whyHiddenNow(element, checksOpacity, width, height)
    : whyHiddenBefore(element, checksOpacity);
};

const whyHiddenNow = (element, checksOpacity, width, height) => {
  if (!element.checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true, opacityProperty: checksOpacity })) return 'style';
  if (!width || !height) return 'size';
  return null;
};

/** What 15 and older go by: also what cuts an element off, turns it away or lies over it. */
const whyHiddenBefore = (element, checksOpacity) => {
  if (nameOf(element) === 'input' && element.type === 'hidden') return 'style';
  const style = styleOf(element);
  if (style.visibility === 'hidden' || style.visibility === 'collapse') return 'style';
  if (checksOpacity) for (let one = element; one; one = parentOf(one)) if (styleOf(one).opacity === '0') return 'opacity';
  for (let one = element; one; one = parentOf(one)) if (styleOf(one).display === 'none') return 'style';
  const closed = element.closest('details:not([open])');
  if (closed && closed !== element && !element.closest('summary')) return 'style';
  if (isTurnedAway(element)) return 'turned away';
  if (!element.offsetWidth && !element.offsetHeight && !element.getClientRects().length) return 'size';
  const isFlat = (one) => one.offsetWidth <= 0 || one.offsetHeight <= 0;
  if (isFlat(element) && (style.overflow === 'hidden' || !hasSeenChild(element))) return 'size';
  for (let one = parentOf(element); one; one = parentOf(one)) {
    const { overflow, overflowX, overflowY } = styleOf(one);
    if (isFlat(one) && [overflow, overflowX, overflowY].includes('hidden') && !['fixed', 'absolute'].includes(style.position)) return 'cut off';
  }
  if (isCutOff(element, style)) return 'cut off';
  if (style.position === 'fixed' || isStuck(element)) {
    const over = elementAt(element, centreOf(element));
    if (over && over !== element && !element.contains(over)) return 'covered';
  }
  return null;
};
const isStuck = (element) => {
  for (let one = element; one && nameOf(one) !== 'body'; one = parentOf(one)) if (['fixed', 'sticky'].includes(styleOf(one).position)) return styleOf(one).position === 'fixed';
  return false;
};
const hasSeenChild = (element) => [...element.childNodes].some((child) => (child.nodeType === 3 ? child.data.trim() && element.getClientRects().length && element.offsetHeight + element.offsetWidth > 0 : isElement(child) && !whyHiddenBefore(child, true)));
const isTurnedAway = (element) => {
  for (let one = element; one && nameOf(one) !== 'html'; one = parentOf(one)) {
    const { transform, backfaceVisibility } = styleOf(one);
    if (transform === 'none') continue;
    const matrix = new DOMMatrix(transform);
    if (!matrix.m11 && !matrix.m12 && !matrix.m13) return true;
    if (!matrix.m22 && !matrix.m21 && !matrix.m23) return true;
    if (backfaceVisibility === 'hidden' && matrix.m33 < 0) return true;
  }
  return false;
};
const isCutOff = (element, style) => {
  const own = element.getBoundingClientRect();
  if (style.position === 'fixed') return false;
  let { position } = style;
  for (let one = parentOf(element); one && !['body', 'html'].includes(nameOf(one)); one = parentOf(one)) {
    const outer = styleOf(one);
    if (position === 'absolute' && outer.position === 'static') continue;
    if ([outer.overflow, outer.overflowX, outer.overflowY].some((way) => ['hidden', 'scroll', 'auto', 'clip'].includes(way))) {
      const box = one.getBoundingClientRect();
      if (own.left >= box.right || own.right <= box.left || own.top >= box.bottom || own.bottom <= box.top) return true;
    }
    ({ position } = outer);
    if (position === 'fixed') return false;
  }
  return false;
};

const isVisible = (element) => !whyHidden(element);

const centreOf = (element) => {
  const { left, top, width, height } = element.getBoundingClientRect();
  return { x: left + width / 2, y: top + height / 2 };
};
/** The topmost element at a point, also inside shadows. */
const elementAt = (element, { x, y }) => {
  let found = element.ownerDocument.elementFromPoint(x, y);
  while (found?.shadowRoot) {
    const inner = found.shadowRoot.elementFromPoint(x, y);
    if (!inner || inner === found) break;
    found = inner;
  }
  return found;
};

const isFocusable = (element) =>
  ['body', 'html'].includes(nameOf(element)) ||
  element.matches('a[href], link[href], button, select, textarea, input, [tabindex], [contenteditable], area[href], iframe, summary, audio[controls], video[controls]') ||
  element.isContentEditable;

const isScrollable = (element) => {
  if (isWindow(element) || isDocument(element)) return true;
  const { overflow, overflowX, overflowY } = styleOf(element);
  const scrolls = (way) => way === 'auto' || way === 'scroll';
  return (element.scrollHeight > element.clientHeight && (scrolls(overflow) || scrolls(overflowY))) || (element.scrollWidth > element.clientWidth && (scrolls(overflow) || scrolls(overflowX)));
};

// `:visible` and `:hidden` mean what Cypress means by them.
$.expr.pseudos.visible = (element) => isVisible(element);
$.expr.pseudos.hidden = (element) => !isVisible(element);
$.expr.pseudos.focus = $.expr.pseudos.focused = (element) => element.getRootNode().activeElement === element && nameOf(element) !== 'body';

const dom = {
  isJquery: isJQuery, isJQuery, isElement: (value) => isElement(value) || isElements(value), isDocument, isWindow,
  isVisible: (value) => isVisible(isJQuery(value) ? value[0] : value), isHidden: (value) => !isVisible(isJQuery(value) ? value[0] : value), isStrictlyHidden: (value) => Boolean(whyHidden(isJQuery(value) ? value[0] : value, { checksOpacity: false })),
  isFocusable: (value) => isFocusable(isJQuery(value) ? value[0] : value), isFocused: (value) => { const element = isJQuery(value) ? value[0] : value; return element.getRootNode().activeElement === element; },
  isAttached: (value) => (isJQuery(value) ? value.toArray() : [value]).every(isAttached), isDetached: (value) => !dom.isAttached(value), isScrollable: (value) => isScrollable(isJQuery(value) ? value[0] : value),
  isDescendent: (outer, inner) => Boolean(outer[0]?.contains(inner[0])), isType: (value, type) => [type].flat().includes((isJQuery(value) ? value[0] : value).type), isInputType: (value, type) => [type].flat().includes((isJQuery(value) ? value[0] : value).type),
  wrap: (value) => $(value), unwrap: (value) => (isJQuery(value) ? value.get() : value), stringify: (value) => describeElements(value), getElements: (value) => (value.length === 1 ? value[0] : value.toArray()),
  getFirstFocusableEl: (value) => { for (let one = (isJQuery(value) ? value[0] : value); one; one = parentOf(one)) if (isFocusable(one)) return $(one); return $(page.document.body); },
  getContainsSelector: (text, filter = '') => containsSelector(text, filter), getFirstDeepestElement: (value) => $(deepest(value.toArray())), getActiveElByDocument: (value) => value[0].ownerDocument.activeElement, getHostContenteditable: (element) => editableHost(element),
  getElementAtPointFromViewport: (doc, x, y) => doc.elementFromPoint(x, y), query: (selector, context) => $(selector, context), isUndefinedOrHTMLBodyDoc: (value) => !value?.[0] || ['body', 'html'].includes(nameOf(value[0])), isSelector: (value, selector) => value.is(selector),
};
