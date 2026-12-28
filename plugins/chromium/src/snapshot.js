// The document as data, for looking at it again later. What did not change since an earlier snapshot of the same
// document is a reference to it: `[[how many snapshots ago, which of its nodes]]`, counting nodes as they end.
(() => {
  // The names that viewers of traces know.
  const NAME = '__playwright_';
  const HINTS = new Set(['preload', 'modulepreload', 'prefetch', 'prerender', 'preconnect', 'dns-prefetch']);
  /** What is known of a node: `{ key, inside, number, index }`. */
  let known = new WeakMap();
  /** The frame that an element shows. */
  const shown = new WeakMap();
  /** The text of styles, and how many rules it has. */
  const counts = new Map();
  let recording;
  const base = document.createElement('base');

  const isLeftOut = (element) => {
    const name = element.localName;
    if (name === 'script' || name === 'noscript') return true;
    if (name === 'meta') return element.httpEquiv.toLowerCase() === 'content-security-policy';
    if (name === 'link') return [...element.relList].some((rel) => HINTS.has(rel.toLowerCase()));
    return name === 'base' && element !== base;
  };

  const rulesOf = (sheet) => {
    try {
      return [...sheet.cssRules].map((rule) => rule.cssText).join('\n');
    } catch {
      return null; // Of another site.
    }
  };

  /** The rules of a `<style>` that scripts changed, which its text does not say. */
  const changedRules = (element) => {
    const { sheet, textContent } = element;
    if (!sheet) return null;
    if (!counts.has(textContent)) {
      const own = new CSSStyleSheet();
      own.replaceSync(textContent);
      counts.set(textContent, own.cssRules.length + (textContent.match(/@import\b/g)?.length ?? 0));
    }
    try {
      return sheet.cssRules.length === counts.get(textContent) ? null : rulesOf(sheet);
    } catch {
      return null;
    }
  };

  const isScript = (url) => /^\s*(javascript|vbscript):/i.test(url);

  const attributesOf = (element, name, marked) => {
    const all = {};
    const say = (what, value) => (all[NAME + what] = String(value));
    if (name === 'INPUT' || name === 'TEXTAREA') {
      if (element.type !== 'file') say('value_', element.value);
      if (element.type === 'checkbox' || element.type === 'radio') say('checked_', element.checked);
    } else if (name === 'OPTION') {
      say('selected_', element.selected);
    } else if (name === 'IFRAME' || name === 'FRAME' || name === 'CANVAS') {
      const { left, top, right, bottom } = element.getBoundingClientRect();
      say('bounding_rect__', JSON.stringify({ left, top, right, bottom }));
    } else if (name === 'IMG') {
      say('current_src__', isScript(element.currentSrc) ? '' : element.currentSrc);
    } else if (name === 'PICTURE') {
      say('current_src__', '');
    } else if (name === 'DIALOG' && element.open) {
      say('dialog_open_', element.matches(':modal') ? 'modal' : 'true');
    }
    if (element.popover && element.matches(':popover-open')) say('popover_open_', true);
    if (element.scrollTop) say('scroll_top_', element.scrollTop);
    if (element.scrollLeft) say('scroll_left_', element.scrollLeft);
    if (marked.has(element)) say('target__', '');
    const isFrame = name === 'IFRAME' || name === 'FRAME';
    for (const { name: attribute, value } of element.attributes) {
      if (attribute === 'integrity' || attribute === 'nonce' || (isFrame && (attribute === 'src' || attribute === 'srcdoc'))) continue;
      if (attribute.startsWith('on') || ((attribute === 'href' || attribute === 'src') && isScript(value))) all[attribute] = '';
      else if (name === 'META' && attribute === 'charset') all[attribute] = 'utf-8';
      else all[attribute] = value;
    }
    if (isFrame) all.src = shown.has(element) ? `/snapshot/${shown.get(element)}` : '';
    return all;
  };

  const take = (number, marked) => {
    let count = 0;
    const defined = new Set();

    /** Answers what is known of a node now, and how to write it. */
    const settle = (node, key, inside, write) => {
      const before = known.get(node);
      if (
        before &&
        before.number < number &&
        before.key === key &&
        before.inside.length === inside.length &&
        before.inside.every((each, at) => each === inside[at].now)
      ) {
        return { now: before, written: [[number - before.number, before.index]] };
      }
      const now = { key, inside: inside.map((each) => each.now), number, index: count++ };
      known.set(node, now);
      return { now, written: write(inside.map((each) => each.written)) };
    };
    const text = (node, value) => settle(node, value, [], () => value);
    const sheet = (from) => {
      const attributes = { [`${NAME}style_sheet_`]: rulesOf(from) ?? '' };
      return settle(from, attributes[`${NAME}style_sheet_`], [], () => ['template', attributes]);
    };
    const childrenOf = (node) => {
      const inside = [];
      for (let child = node.firstChild; child; child = child.nextSibling) {
        if (child.nodeType === Node.TEXT_NODE) inside.push(text(child, child.nodeValue));
        else if (child.nodeType === Node.ELEMENT_NODE && !isLeftOut(child)) inside.push(visit(child));
      }
      return inside;
    };
    const visit = (element) => {
      const name = element.nodeName;
      const inside = [];
      if (element.localName.includes('-') && element.matches(':defined')) defined.add(element.localName);
      const root = element.shadowRoot;
      if (root) {
        const parts = [...childrenOf(root), ...root.adoptedStyleSheets.map(sheet)];
        const attributes = { [`${NAME}shadow_root_`]: 'open' };
        inside.push(settle(root, 'shadow', parts, (written) => ['template', attributes, ...written]));
      }
      if (name === 'HEAD') {
        base.setAttribute('href', document.baseURI);
        inside.push(visit(base));
      }
      const rules = name === 'STYLE' ? changedRules(element) : null;
      if (rules === null) inside.push(...childrenOf(element));
      else inside.push(text(element.firstChild ?? element.sheet, rules));
      if (element === document.documentElement) inside.push(...document.adoptedStyleSheets.map(sheet));
      const attributes = attributesOf(element, name, marked);
      if (name === 'BODY' && defined.size) attributes[`${NAME}custom_elements__`] = [...defined].join(',');
      const isPlain = !inside.length && !Object.keys(attributes).length;
      const write = (written) => (isPlain ? [name] : [name, attributes, ...written]);
      return settle(element, `${name}\0${JSON.stringify(attributes)}`, inside, write);
    };
    return document.documentElement ? visit(document.documentElement).written : ['HTML'];
  };

  return {
    /** Says which frame an element shows. */
    show: (element, frame) => shown.set(element, frame),
    take: (now, number, targets) => {
      if (recording !== now) {
        known = new WeakMap();
        recording = now;
      }
      const began = performance.now();
      const html = take(number, new Set(targets));
      return {
        html,
        doctype: document.doctype?.name,
        frameUrl: document.URL,
        viewport: { width: innerWidth, height: innerHeight },
        collectionTime: performance.now() - began,
      };
    },
  };
})()
