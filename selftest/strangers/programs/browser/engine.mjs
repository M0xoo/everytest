// Runs inside of a page, in a world of its own: finds elements, and says what state they are in.
// It never waits. `page.mjs` asks again until things are as they should be.
export function engine() {
  const clean = text => (text ?? '').replace(/[\u200b\u00ad]/g, '').replace(/\s+/g, ' ').trim();
  const matches = (text, wanted, exact) => {
    if (wanted && typeof wanted === 'object') return new RegExp(wanted.regex, wanted.flags).test(text);
    return exact ? clean(text) === clean(wanted) : clean(text).toLowerCase().includes(clean(wanted).toLowerCase());
  };
  const invalid = message => { throw Object.assign(new Error(message), { invalid: true }); };
  const tag = element => element.localName;
  const up = node => node.assignedSlot ?? node.parentElement ?? node.getRootNode().host ?? null;
  const within = (outer, inner) => { for (let at = inner; at; at = up(at)) if (at === outer) return true; return false; };
  const style = element => element.ownerDocument.defaultView.getComputedStyle(element);

  // All elements below a root in order, open shadow roots included.
  function* below(root) {
    for (const child of root.children ?? []) {
      yield child;
      if (child.shadowRoot) yield* below(child.shadowRoot);
      yield* below(child);
    }
  }
  const query = (root, selector) => {
    const roots = [root];
    if (root.shadowRoot) roots.push(root.shadowRoot);
    for (const element of below(root)) if (element.shadowRoot) roots.push(element.shadowRoot);
    try { return roots.flatMap(one => [...one.querySelectorAll(selector)]); } catch { invalid(`'${selector}' is not a CSS selector this browser knows`); }
  };

  const visible = element => {
    if (!element.isConnected) return false;
    const css = style(element);
    if (css.display === 'contents') return [...element.childNodes].some(child => child.nodeType === 1 ? visible(child) : child.nodeType === 3 && clean(child.data));
    if (css.visibility !== 'visible' || !element.checkVisibility()) return false;
    const box = element.getBoundingClientRect();
    return box.width > 0 && box.height > 0;
  };

  const text = element => {
    if (['script', 'style', 'noscript', 'head'].includes(tag(element))) return '';
    if (tag(element) === 'input' && ['button', 'submit', 'reset'].includes(element.type)) return element.value;
    let all = '';
    for (const child of (element.shadowRoot ?? element).childNodes) {
      if (child.nodeType === 3) all += child.data;
      else if (child.nodeType === 1) all += child.localName === 'br' ? '\n' : text(child);
    }
    return all;
  };

  // ---- Roles and names, after the ARIA in HTML and accname documents, without their rarer parts.
  const INPUTS = { button: 'button', submit: 'button', reset: 'button', image: 'button', checkbox: 'checkbox', radio: 'radio', range: 'slider', number: 'spinbutton', search: 'searchbox', text: 'textbox', email: 'textbox', tel: 'textbox', url: 'textbox' };
  const ROLES = {
    button: 'button', textarea: 'textbox', summary: null, h1: 'heading', h2: 'heading', h3: 'heading', h4: 'heading', h5: 'heading', h6: 'heading',
    ul: 'list', ol: 'list', menu: 'list', li: 'listitem', nav: 'navigation', main: 'main', aside: 'complementary', article: 'article', dialog: 'dialog',
    table: 'table', tr: 'row', td: 'cell', tbody: 'rowgroup', thead: 'rowgroup', tfoot: 'rowgroup', option: 'option', optgroup: 'group', fieldset: 'group',
    details: 'group', progress: 'progressbar', meter: 'meter', output: 'status', hr: 'separator', p: 'paragraph', figure: 'figure', search: 'search',
    strong: 'strong', em: 'emphasis', code: 'code', blockquote: 'blockquote', dt: 'term', dd: 'definition', caption: 'caption', math: 'math', svg: 'img', html: 'document',
    address: 'group', del: 'deletion', ins: 'insertion', time: 'time', sub: 'subscript', sup: 'superscript', dfn: 'term',
  };
  const role = element => {
    const given = element.getAttribute('role')?.trim().split(/\s+/)[0];
    if (given) return given;
    const name = tag(element);
    if (name === 'a' || name === 'area') return element.hasAttribute('href') ? 'link' : 'generic';
    if (name === 'input') return element.list && ['text', 'search', 'email', 'tel', 'url'].includes(element.type) ? 'combobox' : INPUTS[element.type] ?? null;
    if (name === 'select') return element.multiple || element.size > 1 ? 'listbox' : 'combobox';
    if (name === 'img') return element.getAttribute('alt') === '' ? 'presentation' : 'img';
    if (name === 'th') return element.scope === 'row' ? 'rowheader' : 'columnheader';
    if (name === 'header' || name === 'footer') return element.closest('article,aside,main,nav,section') ? 'generic' : name === 'header' ? 'banner' : 'contentinfo';
    if (name === 'section') return nameOf(element) ? 'region' : 'generic';
    if (name === 'form') return nameOf(element) ? 'form' : null;
    return ROLES[name] ?? null;
  };
  const concealed = element => {
    for (let at = element; at; at = up(at)) if (at.getAttribute('aria-hidden') === 'true' || style(at).display === 'none') return true;
    return style(element).visibility !== 'visible';
  };
  const FROM_CONTENT = new Set(['button', 'cell', 'checkbox', 'columnheader', 'gridcell', 'heading', 'link', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'option', 'radio', 'row', 'rowheader', 'switch', 'tab', 'tooltip', 'treeitem']);
  const spoken = (element, seen) => {
    let all = '';
    for (const child of (element.shadowRoot ?? element).childNodes) {
      if (child.nodeType === 3) all += child.data;
      if (child.nodeType !== 1 || concealed(child) || ['script', 'style'].includes(tag(child))) continue;
      const part = nameOf(child, seen, true);
      all += style(child).display.startsWith('inline') ? part : ` ${part} `;
    }
    return all;
  };
  function nameOf(element, seen = new Set(), inside = false) {
    if (seen.has(element)) return '';
    seen.add(element);
    const ids = element.getAttribute('aria-labelledby');
    if (ids && !inside) {
      const named = ids.split(/\s+/).map(id => element.getRootNode().getElementById?.(id)).filter(Boolean);
      if (named.length) return clean(named.map(one => nameOf(one, new Set(), true)).join(' '));
    }
    const label = clean(element.getAttribute('aria-label'));
    if (label) return label;
    const name = tag(element);
    const title = clean(element.getAttribute('title'));
    if (name === 'input' && ['button', 'submit', 'reset'].includes(element.type)) return element.value || title || { submit: 'Submit', reset: 'Reset' }[element.type] || '';
    if (['img', 'area'].includes(name) || (name === 'input' && element.type === 'image')) return clean(element.getAttribute('alt')) || title;
    if (['input', 'select', 'textarea', 'meter', 'progress', 'output'].includes(name)) {
      if (inside && name !== 'select') return element.value ?? '';
      const labels = [...(element.labels ?? [])].map(one => clean(spoken(one, new Set([element])))).filter(Boolean).join(' ');
      return labels || title || clean(element.getAttribute('placeholder'));
    }
    const first = { fieldset: 'legend', table: 'caption', figure: 'figcaption', svg: 'title' }[name];
    const caption = first && [...element.children].find(child => tag(child) === first);
    if (caption && !inside) return clean(spoken(caption, seen)) || title;
    if (inside || name === 'button' || name === 'summary' || FROM_CONTENT.has(element.getAttribute('role') ?? role(element))) {
      const content = spoken(element, seen);
      return inside ? content || title : clean(content) || title;
    }
    return title;
  }
  const checked = element => {
    const box = control(element);
    if (tag(box) === 'input' && ['checkbox', 'radio'].includes(box.type)) return box.indeterminate ? 'mixed' : box.checked;
    const aria = box.getAttribute('aria-checked');
    if (aria === null && !['checkbox', 'radio', 'switch', 'menuitemcheckbox', 'menuitemradio', 'option', 'treeitem'].includes(role(box))) invalid(`${show(box)} is no checkbox or radio button`);
    return aria === 'mixed' ? 'mixed' : aria === 'true';
  };
  const enabled = element => {
    if (element.matches(':disabled')) return false;
    for (let at = element; at; at = up(at)) if (at.getAttribute('aria-disabled') === 'true') return false;
    return true;
  };
  const control = element => (element.closest?.('label')?.control && !element.matches('input,select,textarea,button') ? element.closest('label').control : element);
  const editable = element => enabled(element) && !element.readOnly && element.getAttribute('aria-readonly') !== 'true';

  const fits = (element, step) => {
    if (role(element) !== step.role) return false;
    if (!step.includeHidden && concealed(element)) return false;
    if (step.name !== undefined && step.name !== null && !matches(nameOf(element), step.name, step.exact)) return false;
    const aria = name => element.getAttribute(`aria-${name}`);
    if (step.level != null && Number(aria('level') ?? tag(element).match(/^h(\d)$/)?.[1]) !== step.level) return false;
    if (step.checked != null && checked(element) !== step.checked) return false;
    if (step.disabled != null && enabled(element) === step.disabled) return false;
    if (step.expanded != null && (aria('expanded') === null ? null : aria('expanded') === 'true') !== step.expanded) return false;
    if (step.pressed != null && (aria('pressed') === 'true') !== step.pressed) return false;
    if (step.selected != null && (element.selected ?? aria('selected') === 'true') !== step.selected) return false;
    return true;
  };

  // ---- Selecting
  const KNOWN = new Set(['kind', 'value', 'exact', 'name', 'role', 'index', 'hasText', 'hasNotText', 'has', 'hasNot', 'visible', 'other', 'includeHidden', 'level', 'checked', 'disabled', 'expanded', 'pressed', 'selected']);
  const from = (root, step) => {
    switch (step.kind) {
      case 'css': return query(root, step.value);
      case 'xpath': {
        const found = (root.ownerDocument ?? root).evaluate(root.nodeType === 9 ? step.value : step.value.replace(/^\/(?=\/)/, './'), root, null, 7, null);
        return Array.from({ length: found.snapshotLength }, (_, at) => found.snapshotItem(at)).filter(node => node.nodeType === 1);
      }
      case 'attribute': return [...below(root)].filter(one => one.hasAttribute(step.name) && matches(one.getAttribute(step.name), step.value, step.exact));
      case 'role': return [...below(root)].filter(one => fits(one, step));
      case 'label': return [...below(root)].filter(one => {
        if (one.labels?.length && [...one.labels].some(label => matches(text(label), step.value, step.exact))) return true;
        if (one.hasAttribute('aria-labelledby')) return one.getAttribute('aria-labelledby').split(/\s+/).some(id => matches(text(one.getRootNode().getElementById(id) ?? document.createElement('i')), step.value, step.exact));
        return one.hasAttribute('aria-label') && matches(one.getAttribute('aria-label'), step.value, step.exact);
      });
      case 'text': {
        // The innermost ones: whose text fits, while that of no child does.
        const fit = one => !['script', 'style', 'noscript', 'head', 'title'].includes(tag(one)) && matches(text(one), step.value, step.exact);
        return [...below(root)].filter(one => fit(one) && ![...one.children, ...(one.shadowRoot?.children ?? [])].some(fit));
      }
      default: invalid(`this browser cannot select by '${step.kind}'`);
    }
  };
  function find(target, start = [document]) {
    let found = start;
    for (const step of target) {
      for (const key of Object.keys(step)) if (!KNOWN.has(key)) invalid(`this browser does not know '${key}' of '${step.kind}'`);
      switch (step.kind) {
        case 'nth': { const one = found.at(step.index); found = one ? [one] : []; break; }
        case 'or': { const all = new Set([...found, ...find(step.other, start)]); found = [...all].sort((a, b) => a.compareDocumentPosition(b) & 4 ? -1 : 1); break; }
        case 'and': { const other = new Set(find(step.other, start)); found = found.filter(one => other.has(one)); break; }
        case 'filter': found = found.filter(one =>
          (step.hasText == null || matches(text(one), step.hasText)) && (step.hasNotText == null || !matches(text(one), step.hasNotText))
          && (!step.has || find(step.has, [one]).length) && (!step.hasNot || !find(step.hasNot, [one]).length)
          && (step.visible == null || visible(one) === step.visible)); break;
        case 'frame': found = found.map(one => {
          if (!['iframe', 'frame'].includes(tag(one))) invalid(`${show(one)} is no iframe`);
          return one.contentDocument ?? invalid('this browser does not reach into iframes of another origin');
        }); break;
        default: found = [...new Set(found.flatMap(root => from(root, step)))];
      }
    }
    return found;
  }
  // A short form of an element for messages. What a field holds stays out of it, as it can be a secret.
  const show = element => {
    const copy = element.cloneNode(false);
    copy.removeAttribute('value');
    const open = copy.outerHTML.replace(/<\/[^>]*>$/, '').slice(0, 120);
    const inner = clean(text(element));
    return `${open}${inner.slice(0, 50)}${inner.length > 50 ? '…' : ''}</${tag(element)}>`;
  };
  const one = target => {
    const found = find(target);
    if (found.length > 1) invalid(`strict mode violation: ${found.length} elements fit: ${found.slice(0, 5).map(show).join(', ')}${found.length > 5 ? ', …' : ''}`);
    return found[0];
  };

  // ---- Pointing
  const offset = element => {
    let x = 0, y = 0;
    for (let frame = element.ownerDocument.defaultView.frameElement; frame; frame = frame.ownerDocument.defaultView.frameElement) {
      const box = frame.getBoundingClientRect();
      x += box.x + frame.clientLeft; y += box.y + frame.clientTop;
    }
    return { x, y };
  };
  const hit = (element, x, y) => {
    let at = element.ownerDocument.elementFromPoint(x, y);
    while (at?.shadowRoot) { const inner = at.shadowRoot.elementFromPoint(x, y); if (!inner || inner === at) break; at = inner; }
    return at;
  };
  let pointed = null, tries = 0;

  const PROPERTIES = {
    text: one => one.textContent, inner_text: one => one.innerText ?? invalid(`${show(one)} is no HTML element`), html: one => one.innerHTML,
    value: one => valueOf(one), enabled, editable: one => editable(control(one)), disabled: one => !enabled(one),
    checked: one => checked(one) === true, attribute: (one, name) => one.getAttribute(name),
    box: one => { if (!visible(one)) return null; const { x, y, width, height } = one.getBoundingClientRect(), more = offset(one); return { x: x + more.x, y: y + more.y, width, height }; },
  };
  const valueOf = one => { const field = control(one); return ['input', 'textarea', 'select'].includes(tag(field)) ? field.value : invalid(`${show(one)} is no field`); };

  // What an element is now, as [whether it is as wanted, what to show in a failure].
  const same = (text, wanted, { ignoreCase, part } = {}) => {
    if (wanted && typeof wanted === 'object') return new RegExp(wanted.regex, ignoreCase === true ? [...new Set(`${wanted.flags}i`)].join('') : wanted.flags).test(text);
    const fold = given => (ignoreCase ? String(given).toLowerCase() : String(given));
    return part ? fold(text).includes(fold(wanted)) : fold(text) === fold(wanted);
  };
  const STATES = {
    toBeVisible: [visible, 'visible', 'hidden'], toBeEnabled: [one => enabled(control(one)), 'enabled', 'disabled'],
    toBeDisabled: [one => !enabled(control(one)), 'disabled', 'enabled'], toBeEditable: [one => editable(control(one)), 'editable', 'read only'],
    toBeChecked: [one => checked(one) === true, 'checked', 'unchecked'], toBeFocused: [one => one.getRootNode().activeElement === one, 'focused', 'not focused'],
    toBeEmpty: [one => ['input', 'textarea'].includes(tag(one)) ? !one.value : !clean(text(one)), 'empty', 'not empty'],
    toBeAttached: [() => true, 'attached', 'detached'],
    toBeInViewport: [(one, { ratio = 0 }) => {
      const box = one.getBoundingClientRect(), view = one.ownerDocument.documentElement;
      const wide = Math.min(box.right, view.clientWidth) - Math.max(box.left, 0), high = Math.min(box.bottom, view.clientHeight) - Math.max(box.top, 0);
      return wide > 0 && high > 0 && (wide * high) / (box.width * box.height) >= ratio;
    }, 'in the viewport', 'outside of the viewport'],
  };
  const VALUES = {
    toHaveText: (one, { options }) => (options.useInnerText ? one.innerText : text(one)), toContainText: (one, { options }) => (options.useInnerText ? one.innerText : text(one)),
    toHaveValue: valueOf, toHaveId: one => one.id, toHaveClass: one => one.getAttribute('class') ?? '', toHaveRole: role, toHaveAccessibleName: one => nameOf(one),
    toHaveAttribute: (one, { name }) => one.getAttribute(name), toHaveCSS: (one, { name }) => style(one).getPropertyValue(name),
  };
  const TEXTS = new Set(['toHaveText', 'toContainText', 'toHaveClass', 'toHaveAccessibleName']);

  function judge({ matcher, target = [], expected, options = {}, name }) {
    if (matcher === 'toHaveTitle') return { met: same(typeof expected === 'string' ? clean(document.title) : document.title, typeof expected === 'string' ? clean(expected) : expected, options), saw: document.title };
    if (matcher === 'toHaveURL') return { met: same(location.href, expected, options), saw: location.href };
    if (matcher === 'toHaveCount') { const { length } = find(target); return { met: length === expected, saw: String(length) }; }
    if (matcher === 'toBeHidden') { const element = one(target); const shown = !!element && visible(element); return { met: !shown, saw: shown ? 'visible' : 'hidden' }; }
    if (STATES[matcher]) {
      const [is, yes, no] = STATES[matcher];
      const element = one(target);
      if (!element) return matcher === 'toBeVisible' || matcher === 'toBeAttached' || matcher === 'toBeInViewport' ? { met: !!options.inverted, saw: 'nothing that fits' } : { missing: true };
      const now = is(element, options);
      return { met: now !== !!options.inverted, saw: now ? yes : no };
    }
    const read = VALUES[matcher];
    if (!read) return { unknown: true };
    const part = matcher === 'toContainText';
    const tidy = given => (TEXTS.has(matcher) && typeof given === 'string' ? clean(given) : given);
    const fit = (got, wanted) => got !== null && same(typeof wanted === 'string' ? tidy(got) : got, tidy(wanted), { ...options, part });
    if (Array.isArray(expected)) {
      const all = find(target).map(element => read(element, { options, name }));
      let met = all.length === expected.length && all.every((got, at) => fit(got, expected[at]));
      if (part) { let at = 0; for (const got of all) if (at < expected.length && fit(got, expected[at])) at++; met = at === expected.length; }
      return { met, saw: JSON.stringify(all.map(tidy)) };
    }
    const element = one(target);
    if (!element) return { missing: true };
    const got = read(element, { options, name });
    return { met: expected === undefined ? got !== null : fit(got, expected), saw: got === null ? 'nothing' : tidy(got) };
  }

  const answers = {
    judge,
    /// How far an element is from being ready: `{ wait, detail }`, or where to point.
    ready({ target, force, position, enabled: needsEnabled, press }) {
      const element = one(target);
      if (!element) return { wait: 'find' };
      if (!visible(element)) return { wait: 'visible', detail: show(element) };
      const box = element.getBoundingClientRect();
      const now = [box.x, box.y, box.width, box.height].join();
      const still = pointed?.element === element && pointed.now === now;
      if (pointed?.element !== element) tries = 0;
      pointed = { element, now };
      if (!force && needsEnabled && !enabled(control(element))) return { wait: 'enabled', detail: show(element) };
      if (!force && !still) return { wait: 'still', detail: show(element) };
      const view = element.ownerDocument.documentElement;
      const rect = element.getClientRects()[0];
      let x = position ? box.x + position.x : rect.x + rect.width / 2, y = position ? box.y + position.y : rect.y + rect.height / 2;
      const outside = x < 0 || y < 0 || x >= view.clientWidth || y >= view.clientHeight;
      const top = outside ? null : hit(element, x, y);
      const whole = element.closest('button,a,label,[role=button]') ?? element;
      const open = !outside && !!top && (within(whole, top) || (top.closest('label')?.control === element));
      if (outside || (!open && !force)) {
        // Something may float over one edge, so each attempt brings it somewhere else.
        element.scrollIntoView({ block: ['center', 'end', 'start', 'nearest'][tries++ % 4], inline: 'center', behavior: 'instant' });
        return outside ? { wait: 'visible', detail: `${show(element)}, which is outside of the viewport` } : { wait: 'covered', detail: top ? show(top) : 'nothing' };
      }
      const more = offset(element);
      if (press) pointed = null;
      return { x: x + more.x, y: y + more.y };
    },
    field({ target, text }) {
      const found = one(target);
      if (!found) return { wait: 'find' };
      const element = control(found);
      const type = tag(element) === 'input' ? element.type : null;
      const typed = ['textarea'].includes(tag(element)) || element.isContentEditable || (type && !['button', 'submit', 'reset', 'image', 'checkbox', 'radio', 'file'].includes(type));
      if (!typed) invalid(`${show(element)} is not a field that can be filled in`);
      if (!visible(element)) return { wait: 'visible', detail: show(element) };
      if (!enabled(element)) return { wait: 'enabled', detail: show(element) };
      if (!editable(element)) return { wait: 'enabled', detail: `${show(element)}, which is read only` };
      const secret = answers.secret({ element });
      element.scrollIntoView({ block: 'nearest', behavior: 'instant' });
      element.focus();
      if (type && ['date', 'time', 'datetime-local', 'month', 'week', 'color', 'range'].includes(type)) {
        element.value = text;
        if (element.value !== text) invalid(`the field of type ${type} does not take this text`);
        for (const event of ['input', 'change']) element.dispatchEvent(new Event(event, { bubbles: true, composed: true }));
        return { done: true, secret };
      }
      if (element.select) element.select();
      else element.ownerDocument.getSelection().selectAllChildren(element);
      return { secret, empty: element.isContentEditable ? !element.textContent : !element.value };
    },
    /// Whether what has the focus is where a password goes.
    secret({ element } = {}) {
      let at = element ?? document.activeElement;
      while (!element && (at?.shadowRoot?.activeElement || at?.contentDocument?.activeElement)) at = at.shadowRoot?.activeElement ?? at.contentDocument.activeElement;
      return !!at && (at.type === 'password' || /password|one-time-code/.test(at.getAttribute?.('autocomplete') ?? ''));
    },
    focus({ target }) {
      const element = one(target);
      if (!element) return { wait: 'find' };
      element.focus();
      return {};
    },
    blur({ target }) {
      const element = one(target);
      if (!element) return { wait: 'find' };
      element.blur();
      return {};
    },
    scroll({ target }) {
      const element = one(target);
      if (!element) return { wait: 'find' };
      if (!visible(element)) return { wait: 'visible', detail: show(element) };
      element.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
      return {};
    },
    choose({ target, options }) {
      const found = one(target);
      if (!found) return { wait: 'find' };
      const list = control(found);
      if (tag(list) !== 'select') invalid(`${show(list)} is no select`);
      if (!visible(list)) return { wait: 'visible', detail: show(list) };
      if (!enabled(list)) return { wait: 'enabled', detail: show(list) };
      const chosen = options.map(wanted => [...list.options].find((option, index) => typeof wanted === 'string' ? option.value === wanted || clean(option.label) === clean(wanted)
        : (wanted.value == null || option.value === wanted.value) && (wanted.label == null || clean(option.label) === clean(wanted.label)) && (wanted.index == null || index === wanted.index)));
      if (chosen.includes(undefined)) return { wait: 'find', detail: 'an option that fits' };
      if (chosen.length > 1 && !list.multiple) invalid(`${show(list)} takes one option only`);
      for (const option of list.options) option.selected = chosen.includes(option);
      for (const event of ['input', 'change']) list.dispatchEvent(new Event(event, { bubbles: true, composed: true }));
      return { values: chosen.map(option => option.value) };
    },
    read({ target, property, name }) {
      if (property === 'count') return { value: find(target).length };
      if (property === 'all_text') return { value: find(target).map(PROPERTIES.text) };
      if (property === 'all_inner_text') return { value: find(target).map(PROPERTIES.inner_text) };
      if (!PROPERTIES[property] && property !== 'visible' && property !== 'hidden') return { unknown: true };
      const element = one(target);
      if (property === 'visible') return { value: !!element && visible(element) };
      if (property === 'hidden') return { value: !element || !visible(element) };
      return element ? { value: PROPERTIES[property](element, name) } : { wait: 'find' };
    },
    wait({ target, state }) {
      const element = one(target);
      const shown = !!element && visible(element);
      const met = { attached: !!element, detached: !element, visible: shown, hidden: !shown }[state];
      if (met === undefined) return { unknown: true };
      return met ? {} : { wait: element ? 'visible' : 'find', detail: element ? show(element) : undefined };
    },
    loaded: () => document.readyState,
    content: () => `${document.doctype ? `<!DOCTYPE ${document.doctype.name}>` : ''}${document.documentElement?.outerHTML ?? ''}`,
    title: () => document.title,
    nodes: ({ target, all }) => (all ? find(target) : [one(target)].filter(Boolean)),
  };
  globalThis.ownBrowser = (name, given) => {
    try { return answers[name](given); } catch (error) { if (!error.invalid) throw error; return { invalid: error.message }; }
  };
}
