// Runs in an isolated world of every document: finds elements the way a person would describe
// them, and waits for conditions by watching the page instead of polling it from outside.
(() => {
  if (globalThis.__everytest) return;

  const normalize = (text) => (text ?? '').replace(/[\u200b\u00ad]/g, '').replace(/\s+/g, ' ').trim();
  class Invalid extends Error {}

  // --- the clock ---

  /** What is to run later. In a page without scripts no timer runs and no event arrives: the browser plugin calls `tick` there. */
  const alarms = new Set();
  let isTicked = false;

  const alarm = (start) => (run, delay = 0, ...given) => {
    const set = { at: performance.now() + delay, ring: () => alarms.delete(set) && run(...given) };
    alarms.add(set);
    set.id = start(set.ring, delay);
    return set;
  };
  const setTimeout = alarm((ring, delay) => globalThis.setTimeout(ring, delay));
  const requestAnimationFrame = alarm((ring) => globalThis.requestAnimationFrame(ring));
  const requestIdleCallback = alarm((ring) => globalThis.requestIdleCallback(ring));
  const clearTimeout = (set) => {
    alarms.delete(set);
    globalThis.clearTimeout(set.id);
  };

  function tick() {
    isTicked = true;
    for (const set of [...alarms]) if (set.at <= performance.now()) set.ring();
    for (const wake of waiting) wake();
  }

  // --- text patterns: a string, or { regex, flags } ---

  const toRegex = (pattern) => new RegExp(pattern.regex, pattern.flags.replace(/[gy]/g, ''));
  const isRegex = (pattern) => typeof pattern === 'object' && pattern !== null && 'regex' in pattern;

  /** Matches as locators do: case-insensitive substring unless `exact`. */
  function textMatcher(pattern, exact) {
    if (isRegex(pattern)) {
      const regex = toRegex(pattern);
      return (text) => regex.test(text ?? '');
    }
    const wanted = normalize(String(pattern));
    if (exact) return (text) => normalize(text) === wanted;
    const lower = wanted.toLowerCase();
    return (text) => normalize(text).toLowerCase().includes(lower);
  }

  // --- the element tree, through open shadow roots ---

  const childrenOf = (node) => (node.shadowRoot ? [...node.shadowRoot.children, ...node.children] : node.children);
  const parentOf = (element) => element.assignedSlot ?? element.parentElement ?? element.getRootNode().host ?? null;

  function* descendants(root) {
    if (root.shadowRoot) yield* descendants(root.shadowRoot);
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      yield node;
      if (node.shadowRoot) yield* descendants(node.shadowRoot);
    }
  }

  function queryCss(root, css) {
    if (ADDITIONS.test(css)) return new CssQuery(root, css).run();
    if (/^\s*[>+~]/.test(css)) return queryRelative(root, css);
    const found = [];
    const visit = (scope) => {
      try {
        found.push(...scope.querySelectorAll(css));
      } catch {
        throw invalid(css);
      }
      const walker = document.createTreeWalker(scope, NodeFilter.SHOW_ELEMENT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) if (node.shadowRoot) visit(node.shadowRoot);
    };
    if (root.shadowRoot) visit(root.shadowRoot);
    visit(root);
    return found;
  }

  /** What a selector like `> li` finds from `root`, whose children include those of its shadow root. */
  function queryRelative(root, css) {
    const from = (scope, name) => (scope ? [...scope.querySelectorAll(css.replace(/(^|,)\s*(?=[>+~])/g, `$1${name} `))] : []);
    try {
      return [...from(root.shadowRoot, ':host'), ...from(root, ':scope')];
    } catch {
      throw invalid(css);
    }
  }

  // --- CSS with Playwright's additions ---

  const ADDITIONS = /:(?:has-text|text-is|text-matches|text|visible|nth-match|light|right-of|left-of|above|below|near)(?![\w-])/;

  function invalid(css) {
    return new Invalid(`"${css}" is not a valid CSS selector`);
  }

  /** The position behind the bracket, quote or escape that begins at `at`, or behind the character there. */
  function skip(css, at) {
    const closing = { '(': ')', '[': ']' }[css[at]];
    if (css[at] === '\\') return at + 2;
    if (css[at] === '"' || css[at] === "'") {
      let end = at + 1;
      while (end < css.length && css[end] !== css[at]) end += css[end] === '\\' ? 2 : 1;
      if (end >= css.length) throw invalid(css);
      return end + 1;
    }
    if (!closing) return at + 1;
    let end = at + 1;
    while (end < css.length && css[end] !== closing) end = skip(css, end);
    if (end >= css.length) throw invalid(css);
    return end + 1;
  }

  function splitList(css) {
    const pieces = [''];
    for (let at = 0; at < css.length; ) {
      const end = skip(css, at);
      if (css[at] === ',') pieces.push('');
      else pieces[pieces.length - 1] += css.slice(at, end);
      at = end;
    }
    return pieces.map((piece) => piece.trim());
  }

  const unquoted = (text) => (/^(["']).*\1$/s.test(text) ? text.slice(1, -1).replace(/\\(.)/gs, '$1') : text);

  /** One selector without commas: what each element in the chain has to be, and how it relates to the one before. */
  function parseChain(css) {
    const chain = [{ relation: '', plain: '', added: [] }];
    for (let at = 0; at < css.length; ) {
      const [relation, sign] = /^\s*([>+~])\s*|^\s+/.exec(css.slice(at)) ?? [];
      if (relation) {
        chain.push({ relation: sign ?? ' ', plain: '', added: [] });
        at += relation.length;
        continue;
      }
      const last = chain[chain.length - 1];
      const name = /^:([\w-]+)/.exec(css.slice(at))?.[1];
      const end = name ? at + name.length + 1 : skip(css, at);
      const behind = name && css[end] === '(' ? skip(css, end) : end;
      const whole = css.slice(at, behind);
      if (name && ADDITIONS.test(whole)) {
        last.added.push({ name, given: behind > end ? splitList(css.slice(end + 1, behind - 1)) : [] });
      } else {
        last.plain += whole;
      }
      at = behind;
    }
    if (chain[0].relation === '' && !chain[0].plain && !chain[0].added.length && chain.length > 1) chain.shift();
    return chain;
  }

  const DISTANCES = {
    'right-of': (a, b) => [a.left - b.right, Math.max(b.bottom - a.bottom, 0) + Math.max(a.top - b.top, 0)],
    'left-of': (a, b) => [b.left - a.right, Math.max(b.bottom - a.bottom, 0) + Math.max(a.top - b.top, 0)],
    above: (a, b) => [b.top - a.bottom, Math.max(a.left - b.left, 0) + Math.max(b.right - a.right, 0)],
    below: (a, b) => [a.top - b.bottom, Math.max(a.left - b.left, 0) + Math.max(b.right - a.right, 0)],
    near: (a, b) => [[a.left - b.right, b.left - a.right, b.top - a.bottom, a.top - b.bottom].reduce((sum, gap) => sum + Math.max(gap, 0), 0), 0],
  };

  /** Finds what one selector describes, remembering what it has worked out on the way. */
  class CssQuery {
    constructor(root, css) {
      [this.root, this.css] = [root, css];
      this.lists = new Map();
      this.found = new Map();
      this.distances = new Map();
    }

    list(css) {
      if (!this.lists.has(css)) this.lists.set(css, splitList(css).map(parseChain));
      return this.lists.get(css);
    }

    all(css, root = this.root) {
      if (root !== this.root) return new CssQuery(root, css).all(css);
      if (!this.found.has(css)) {
        const candidates = this.list(css).flatMap((chain) =>
          queryCss(root, chain.at(-1).plain || '*').filter((element) => this.fits(element, chain, chain.length - 1)));
        this.found.set(css, [...new Set(candidates)].sort(documentOrder));
      }
      return this.found.get(css);
    }

    is(element, css) {
      return this.list(css).some((chain) => this.fits(element, chain, chain.length - 1));
    }

    fits(element, chain, at) {
      const { relation, plain, added } = chain[at];
      try {
        if (plain && !element.matches(plain)) return false;
      } catch {
        throw invalid(this.css);
      }
      if (!added.every((one) => this.satisfies(element, one))) return false;
      if (at === 0) return relation === '' || this.isRelated(element, relation, (other) => other === this.root);
      return this.isRelated(element, relation, (other) => this.fits(other, chain, at - 1));
    }

    isRelated(element, relation, accepts) {
      const next = relation === '+' || relation === '~' ? (from) => from.previousElementSibling : parentOf;
      let other = next(element);
      if (relation === '>' || relation === '+') return other !== null && accepts(other);
      while (other && !accepts(other)) other = next(other);
      return other !== null;
    }

    satisfies(element, { name, given }) {
      const text = () => unquoted(given[0] ?? '');
      const innermost = (matches) =>
        !SILENT.has(element.nodeName) && matches(textOf(element)) && ![...childrenOf(element)].some((child) => matches(textOf(child)));
      switch (name) {
        case 'visible': return isVisible(element);
        case 'light': return this.is(element, given.join(','));
        case 'has-text': return !SILENT.has(element.nodeName) && textMatcher(text())(textOf(element));
        case 'text': return innermost(textMatcher(text()));
        case 'text-is': return innermost(textMatcher(text(), true));
        case 'text-matches': return innermost(textMatcher({ regex: text(), flags: unquoted(given[1] ?? '') }));
        case 'nth-match': return this.all(given.slice(0, -1).join(','))[Number(given.at(-1)) - 1] === element;
        case 'is': case 'where': return this.is(element, given.join(','));
        case 'not': return !this.is(element, given.join(','));
        case 'has': return new CssQuery(element, this.css).all(given.join(',')).length > 0;
      }
      if (!DISTANCES[name]) throw invalid(this.css);
      const isLimited = /^[\d.]+$/.test(given.at(-1));
      const most = isLimited ? Number(given.at(-1)) : name === 'near' ? 50 : Infinity;
      const others = (isLimited ? given.slice(0, -1) : given).join(',');
      const box = element.getBoundingClientRect();
      const distances = this.all(others).filter((other) => other !== element).map((other) => {
        const [distance, offset] = DISTANCES[name](box, other.getBoundingClientRect());
        return distance < 0 || distance > most ? Infinity : distance + offset;
      });
      const nearest = Math.min(...distances);
      if (nearest < Infinity) this.distances.set(element, nearest);
      return nearest < Infinity;
    }

    run() {
      const found = this.all(this.css);
      const distance = (element) => this.distances.get(element) ?? 0;
      return this.distances.size ? [...found].sort((a, b) => distance(a) - distance(b)) : found;
    }
  }

  const SILENT = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'HEAD', 'TEMPLATE']);

  function textOf(element) {
    if (element instanceof HTMLInputElement && ['submit', 'button', 'reset'].includes(element.type)) return element.value;
    const isPlain = !element.firstElementChild || !element.querySelector('script, style, noscript, head');
    if (!element.shadowRoot && isPlain) return element.textContent;
    return [...(element.shadowRoot?.childNodes ?? []), ...element.childNodes]
      .map((node) => {
        if (node.nodeType === Node.TEXT_NODE) return node.data;
        return node.nodeType === Node.ELEMENT_NODE && !SILENT.has(node.nodeName) ? textOf(node) : '';
      })
      .join('');
  }

  /** The innermost elements whose text matches. */
  function queryText(root, matches) {
    const found = [];
    const visit = (element) => {
      if (SILENT.has(element.nodeName)) return false;
      let inside = false;
      for (const child of childrenOf(element)) inside = visit(child) || inside;
      if (inside) return true;
      if (!matches(textOf(element))) return false;
      found.push(element);
      return true;
    };
    if (root instanceof Element) visit(root);
    else for (const child of childrenOf(root)) visit(child);
    return found.sort(documentOrder);
  }

  const documentOrder = (a, b) => (a === b ? 0 : a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1);

  // --- accessibility: roles and names ---

  const INPUT_ROLES = {
    button: 'button', checkbox: 'checkbox', file: 'button', image: 'button', number: 'spinbutton', radio: 'radio', range: 'slider',
    reset: 'button', search: 'searchbox', submit: 'button', email: 'textbox', tel: 'textbox', text: 'textbox', url: 'textbox',
  };
  const SECTIONS = 'article:not([role]),aside:not([role]),main:not([role]),nav:not([role]),section:not([role]),[role=article],[role=complementary],[role=main],[role=navigation],[role=region]';
  const landmark = (role) => (element) => (element.closest(SECTIONS) ? null : role);
  const named = (role) => (element) => (element.hasAttribute('aria-label') || element.hasAttribute('aria-labelledby') ? role : null);
  const TAG_ROLES = {
    A: (e) => (e.hasAttribute('href') ? 'link' : null), AREA: (e) => (e.hasAttribute('href') ? 'link' : null),
    ARTICLE: 'article', ASIDE: 'complementary', BLOCKQUOTE: 'blockquote', BUTTON: 'button', CAPTION: 'caption', CODE: 'code',
    DATALIST: 'listbox', DEL: 'deletion', DETAILS: 'group', DFN: 'term', DIALOG: 'dialog', DT: 'term', EM: 'emphasis', DD: 'definition',
    FIELDSET: 'group', FIGURE: 'figure', FOOTER: landmark('contentinfo'), FORM: named('form'),
    H1: 'heading', H2: 'heading', H3: 'heading', H4: 'heading', H5: 'heading', H6: 'heading', HEADER: landmark('banner'),
    HR: 'separator', HTML: 'document',
    IMG: (e) => (e.getAttribute('alt') === '' && !e.title && !saysMore(e, '') && !hasTabIndex(e) ? 'presentation' : 'img'),
    INPUT: (e) => (e.list && ['text', 'search', 'email', 'tel', 'url'].includes(e.type) ? 'combobox' : (INPUT_ROLES[e.type] ?? (e.type === 'hidden' ? null : 'textbox'))),
    INS: 'insertion', LI: 'listitem', MAIN: 'main', MARK: 'mark', MATH: 'math', MENU: 'list', METER: 'meter', NAV: 'navigation', OL: 'list',
    OPTGROUP: 'group', OPTION: 'option', OUTPUT: 'status', P: 'paragraph', PROGRESS: 'progressbar', SEARCH: 'search', SECTION: named('region'),
    SELECT: (e) => (e.multiple || e.size > 1 ? 'listbox' : 'combobox'), STRONG: 'strong', SUB: 'subscript', SUP: 'superscript', SVG: 'img',
    TABLE: 'table', TBODY: 'rowgroup', TD: (e) => (['grid', 'treegrid'].includes(explicitRole(e.closest('table'))) ? 'gridcell' : 'cell'), TEXTAREA: 'textbox',
    TFOOT: 'rowgroup', TH: headerRole, THEAD: 'rowgroup', TIME: 'time', TR: 'row', UL: 'list',
  };

  const ROLES = new Set([
    'alert', 'alertdialog', 'application', 'article', 'banner', 'blockquote', 'button', 'caption', 'cell', 'checkbox', 'code', 'columnheader',
    'combobox', 'complementary', 'contentinfo', 'definition', 'deletion', 'dialog', 'directory', 'document', 'emphasis', 'feed', 'figure', 'form',
    'generic', 'grid', 'gridcell', 'group', 'heading', 'img', 'insertion', 'link', 'list', 'listbox', 'listitem', 'log', 'main', 'mark',
    'marquee', 'math', 'menu', 'menubar', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'meter', 'navigation', 'none', 'note', 'option',
    'paragraph', 'presentation', 'progressbar', 'radio', 'radiogroup', 'region', 'row', 'rowgroup', 'rowheader', 'scrollbar', 'search',
    'searchbox', 'separator', 'slider', 'spinbutton', 'status', 'strong', 'subscript', 'superscript', 'switch', 'tab', 'table', 'tablist',
    'tabpanel', 'term', 'textbox', 'time', 'timer', 'toolbar', 'tooltip', 'tree', 'treegrid', 'treeitem',
  ]);
  const explicitRole = (element) => element?.getAttribute('role')?.toLowerCase().split(/\s+/).find((role) => ROLES.has(role)) ?? null;

  // The parents whose lack of meaning these share.
  const PARTS_OF = {
    DD: ['DL', 'DIV'], DIV: ['DL'], DT: ['DL', 'DIV'], LI: ['OL', 'UL'], TBODY: ['TABLE'], TD: ['TR'], TFOOT: ['TABLE'], TH: ['TR'],
    THEAD: ['TABLE'], TR: ['THEAD', 'TBODY', 'TFOOT', 'TABLE'],
  };

  const hasTabIndex = (element) => element.hasAttribute('tabindex') && !Number.isNaN(Number(element.getAttribute('tabindex')));
  const UNNAMEABLE = ['', 'caption', 'code', 'deletion', 'emphasis', 'generic', 'insertion', 'paragraph', 'presentation', 'strong', 'subscript', 'superscript'];
  const GLOBAL =
    '[aria-atomic],[aria-busy],[aria-controls],[aria-current],[aria-describedby],[aria-details],[aria-dropeffect],[aria-flowto],[aria-grabbed],[aria-hidden],[aria-keyshortcuts],[aria-live],[aria-owns],[aria-relevant]';

  /** Whether an element of this role says something of itself that any element can. */
  const saysMore = (element, role) =>
    element.matches(GLOBAL) || (role !== 'generic' && element.hasAttribute('aria-roledescription')) ||
    ((!role || !UNNAMEABLE.includes(role)) && element.matches('[aria-label],[aria-labelledby]'));

  /** `role=presentation` does not count for what can be used, or says more of itself. */
  function isPresentation(element, role) {
    if (saysMore(element, role)) return false;
    const isFocusable = element.matches('button,details,select,textarea,a[href],area[href],input:not([hidden])') || hasTabIndex(element);
    return !isFocusable || (DISABLEABLE.has(element.nodeName) && element.matches(':disabled'));
  }

  function headerRole(cell) {
    if (['col', 'colgroup'].includes(cell.scope)) return 'columnheader';
    if (['row', 'rowgroup'].includes(cell.scope)) return 'rowheader';
    const around = [cell.previousElementSibling, cell.nextElementSibling];
    if (!around[0] && !around[1]) return cell.parentElement?.nodeName === 'TR' && cell.closest('table')?.rows.length <= 1 ? null : 'columnheader';
    if (around.every((other) => other?.nodeName === 'TH')) return 'columnheader';
    return around.some((other) => other?.nodeName === 'TD' && (other.children.length || other.textContent.trim())) ? 'rowheader' : 'columnheader';
  }

  function impliedRole(element) {
    const rule = TAG_ROLES[element.nodeName.toUpperCase()];
    const role = typeof rule === 'function' ? rule(element) : rule;
    if (!role) return null;
    for (let part = element, whole; PARTS_OF[part.nodeName]?.includes((whole = parentOf(part))?.nodeName); part = whole) {
      if (['none', 'presentation'].includes(explicitRole(whole)) && isPresentation(whole, 'presentation')) return 'presentation';
    }
    return role;
  }

  function roleOf(element) {
    const role = explicitRole(element);
    if (!role) return impliedRole(element);
    if (!['none', 'presentation'].includes(role)) return role;
    const implied = impliedRole(element);
    return isPresentation(element, implied) ? 'presentation' : implied;
  }

  function hiddenFromAccessibility(element) {
    if (SILENT.has(element.nodeName)) return true;
    if (getComputedStyle(element).visibility !== 'visible') return true;
    for (let node = element; node; node = parentOf(node)) {
      if (node.getAttribute('aria-hidden') === 'true') return true;
      if (getComputedStyle(node).display === 'none') return true;
    }
    return false;
  }

  // What these are cannot be told by naming them.
  const NAMELESS = new Set([
    'caption', 'code', 'definition', 'deletion', 'emphasis', 'generic', 'insertion', 'mark', 'paragraph', 'presentation', 'strong', 'subscript',
    'suggestion', 'superscript', 'term', 'time',
  ]);

  const NAMED_BY_CONTENT = new Set([
    'button', 'cell', 'checkbox', 'columnheader', 'gridcell', 'heading', 'link', 'menuitem', 'menuitemcheckbox', 'menuitemradio',
    'option', 'radio', 'row', 'rowheader', 'switch', 'tab', 'tooltip', 'treeitem',
  ]);

  /** What adds its content to the name of an element around it. Others, such as a group of tree items, are left out. */
  const ADDS_CONTENT = new Set([
    ...NAMED_BY_CONTENT, '', 'caption', 'code', 'contentinfo', 'definition', 'deletion', 'emphasis', 'insertion', 'list', 'listitem', 'mark',
    'none', 'paragraph', 'presentation', 'region', 'rowgroup', 'section', 'strong', 'subscript', 'superscript', 'table', 'term', 'time',
  ]);

  const referenced = (element, attribute) =>
    (element.getAttribute(attribute) ?? '').split(/\s+/).filter(Boolean).map((id) => element.getRootNode().getElementById?.(id)).filter(Boolean);

  /** Whether something hidden is read right now because an element refers to it: then all in it counts. */
  let isReadHidden = false;

  /** What an element that another refers to adds to the name of that one. */
  function referredPart(element, owner, naming) {
    const before = isReadHidden;
    isReadHidden = hiddenFromAccessibility(element);
    try {
      return partOf(element, owner, naming);
    } finally {
      isReadHidden = before;
    }
  }

  /** What an element adds to the name of `owner`, as a `label` or its `content`; `naming` collects those that add something. */
  function partOf(element, owner, naming, nested = 'label') {
    const text = nameOf(element, nested, owner, naming);
    if (normalize(text)) naming?.add(element);
    return text;
  }

  function contentName(element, owner, naming, nested) {
    const parts = [];
    const pseudo = (which) => {
      const content = getComputedStyle(element, which).content;
      if (/^".*"$/.test(content)) parts.push(content.slice(1, -1));
    };
    pseudo('::before');
    for (const node of [...(element.shadowRoot?.childNodes ?? []), ...element.childNodes]) {
      if (node.nodeType === Node.TEXT_NODE) parts.push(node.data);
      else if (node.nodeType === Node.ELEMENT_NODE && !(isReadHidden ? SILENT.has(node.nodeName) : hiddenFromAccessibility(node))) {
        const block = getComputedStyle(node).display !== 'inline' || node.nodeName === 'BR';
        const text = partOf(node, owner, naming, nested);
        parts.push(block ? ` ${text} ` : text);
      }
    }
    pseudo('::after');
    return parts.join('');
  }

  /**
   * The accessible name, by the parts of the accname algorithm that pages rely on.
   * `owner` is the element a `<label>` is read for: what it holds is not part of its own name.
   * With `aria-labelledby` it is: there is no owner then.
   */
  function descriptionOf(element) {
    const described = referenced(element, 'aria-describedby');
    if (described.length) return normalize(described.map((part) => referredPart(part, null)).join(' '));
    const description = normalize(element.getAttribute('aria-description'));
    return description || (normalize(element.title) === nameOf(element) ? '' : normalize(element.title));
  }

  /** What is said to be wrong with an element, which counts only while something is. */
  function complaintOf(element) {
    const isInvalid = !['', 'false', null].includes(element.getAttribute('aria-invalid')) || element.validity?.valid === false;
    if (!isInvalid) return '';
    return normalize(referenced(element, 'aria-errormessage').map((part) => part.textContent).join(' '));
  }

  /** What an element adds to a name that it is one of the labels of. */
  function ownNameOf(element, naming) {
    const label = normalize(element.getAttribute('aria-label'));
    if (label || ['INPUT', 'TEXTAREA', 'SELECT'].includes(element.nodeName)) return label;
    return normalize(contentName(element, element, naming, 'label')) || normalize(element.title);
  }

  /** What a field adds to the name of what it stands in: its value, whatever it is called itself. Undefined for what is no field. */
  function valueInName(element, owner, naming) {
    const role = roleOf(element);
    const tag = element.nodeName.toUpperCase();
    // Names end up in reports, and a password must not.
    if (role === 'textbox' && element.type === 'password') return '';
    if (role === 'textbox') return ['INPUT', 'TEXTAREA'].includes(tag) ? element.value : element.textContent;
    if (role === 'combobox' || role === 'listbox') {
      if (tag === 'SELECT') return [...element.selectedOptions].map((option) => partOf(option, owner, naming)).join(' ');
      const within = (root) => [root, ...referenced(root, 'aria-owns')].flatMap((part) => [part, ...part.querySelectorAll('*')]);
      const list = role === 'listbox' ? element : within(element).find((part) => roleOf(part) === 'listbox');
      const selected = list ? within(list).filter((part) => part.getAttribute('aria-selected') === 'true' && roleOf(part) === 'option') : [];
      if (!selected.length && tag === 'INPUT') return element.value;
      return selected.map((option) => partOf(option, owner, naming)).join(' ');
    }
    if (['progressbar', 'scrollbar', 'slider', 'spinbutton', 'meter'].includes(role)) {
      return element.getAttribute('aria-valuetext') ?? element.getAttribute('aria-valuenow') ?? element.getAttribute('value') ?? '';
    }
    return role === 'menu' ? '' : undefined;
  }

  function nameOf(element, nested = undefined, owner = element, naming = undefined) {
    if (nested ? element === owner : NAMELESS.has(roleOf(element))) return '';
    if (!nested) {
      const labelled = referenced(element, 'aria-labelledby');
      if (labelled.length) return normalize(labelled.map((label) => (label === element ? ownNameOf(element, naming) : referredPart(label, null, naming))).join(' '));
    }
    const value = nested ? valueInName(element, owner, naming) : undefined;
    if (value !== undefined) return value;
    const label = normalize(element.getAttribute('aria-label'));
    if (label) return label;

    const tag = element.nodeName.toUpperCase();
    if (nested && tag === 'INPUT') return ['checkbox', 'radio'].includes(element.type) ? '' : element.value;
    if (tag === 'INPUT' && ['button', 'submit', 'reset'].includes(element.type)) {
      return element.value || { submit: 'Submit', reset: 'Reset' }[element.type] || element.title;
    }
    if (element.labels?.length) return normalize([...element.labels].map((item) => referredPart(item, element, naming)).join(' '));
    if (tag === 'INPUT' && element.type === 'file') return 'Choose File';
    if (tag === 'IMG' || tag === 'AREA' || (tag === 'INPUT' && element.type === 'image')) return normalize(element.alt || element.title);
    const caption = { FIELDSET: 'legend', TABLE: 'caption', FIGURE: 'figcaption', SVG: 'title' }[tag];
    if (caption) {
      const child = [...element.children].find((item) => item.nodeName.toLowerCase() === caption);
      if (child) return normalize(child.textContent);
    }
    if (nested === 'label' || tag === 'SUMMARY' || (nested ? ADDS_CONTENT : NAMED_BY_CONTENT).has(roleOf(element) ?? '')) {
      const text = contentName(element, owner, naming, nested ?? 'content');
      if (normalize(text)) return nested ? text : normalize(text);
    }
    return normalize(element.title || element.getAttribute('placeholder'));
  }

  // --- element state ---

  const boxesOf = (drawn) => [...drawn.getClientRects()].filter((box) => box.width > 0 && box.height > 0);

  function rangeOf(text) {
    const range = document.createRange();
    range.selectNodeContents(text);
    return range;
  }

  function isVisible(element) {
    if (!element.isConnected) return false;
    const style = getComputedStyle(element);
    if (style.display === 'contents') return [...element.childNodes].some((node) => (node.nodeType === Node.ELEMENT_NODE ? isVisible(node) : node.nodeType === Node.TEXT_NODE && boxesOf(rangeOf(node)).length > 0));
    if (style.visibility !== 'visible' || !element.checkVisibility()) return false;
    const box = element.getBoundingClientRect();
    return box.width > 0 && box.height > 0;
  }

  const DISABLEABLE = new Set(['BUTTON', 'SELECT', 'INPUT', 'TEXTAREA', 'OPTION', 'OPTGROUP', 'FIELDSET']);
  const ARIA_DISABLEABLE = new Set([
    'application', 'button', 'checkbox', 'columnheader', 'combobox', 'composite', 'grid', 'gridcell', 'group', 'input', 'link', 'listbox', 'menu', 'menubar',
    'menuitem', 'menuitemcheckbox', 'menuitemradio', 'option', 'radio', 'radiogroup', 'row', 'rowheader', 'scrollbar', 'searchbox', 'select', 'separator',
    'slider', 'spinbutton', 'switch', 'tab', 'tablist', 'textbox', 'toolbar', 'tree', 'treegrid', 'treeitem',
  ]);
  function isDisabled(element) {
    if (element.nodeName !== 'FIELDSET' && DISABLEABLE.has(element.nodeName) && element.matches(':disabled')) return true;
    if (!ARIA_DISABLEABLE.has(roleOf(element))) return false;
    for (let node = element; node; node = parentOf(node)) {
      const value = node.getAttribute('aria-disabled')?.toLowerCase();
      if (value === 'true' || value === 'false') return value === 'true';
    }
    return false;
  }

  const isEditable = (element) => !isDisabled(element) && !element.readOnly && element.getAttribute('aria-readonly') !== 'true';

  function isChecked(element) {
    if (element instanceof HTMLInputElement && ['checkbox', 'radio'].includes(element.type)) return element.checked;
    if (!['checkbox', 'radio', 'switch', 'menuitemcheckbox', 'menuitemradio', 'option', 'treeitem'].includes(roleOf(element))) {
      throw new Invalid(`${describe(element)} is not a checkbox or radio button`);
    }
    return element.getAttribute('aria-checked') === 'true';
  }

  const takesText = (element) => element.isContentEditable || element.matches('input, textarea, select');

  /** What takes the input meant for an element: the button around it or the field of its label, unless it takes input itself. */
  function controlOf(element) {
    if (!takesText(element)) element = element.closest('button, [role=button], [role=checkbox], [role=radio]') ?? element;
    if (element.isContentEditable || element.matches('a, input, textarea, button, select, option, optgroup, [role=link], [role=button], [role=checkbox], [role=radio]')) return element;
    return element.closest('label')?.control ?? element;
  }

  // --- locators: a list of parts, each narrowing the last ---

  /** Elements that the test holds on to, by number. */
  const held = new Map();
  const numbers = new WeakMap();

  function introduce(element) {
    if (!numbers.has(element)) {
      numbers.set(element, held.size);
      held.set(held.size, new WeakRef(element));
    }
    return { kind: 'known', number: numbers.get(element) };
  }

  /** Ways to find elements that tests brought. */
  const engines = {};

  const FINDERS = {
    nothing: () => [],
    ref: (root, part) => [pointedOut.get(part.value)].filter((element) => element?.isConnected),
    known: (root, part) => {
      const element = held.get(part.number)?.deref();
      if (!element?.isConnected) throw new Invalid('the element is not attached to the document any more');
      return [element];
    },
    frame: () => {
      throw new Invalid('a filter cannot look into another frame');
    },
    css: (root, part) => queryCss(root, part.value),
    custom: (root, part) => {
      engines[part.name] ??= (0, eval)(part.source);
      return [...engines[part.name].queryAll(root, part.value)];
    },
    xpath: (root, part) => {
      const result = document.evaluate(part.value, root, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE);
      return Array.from({ length: result.snapshotLength }, (_, i) => result.snapshotItem(i)).filter((node) => node.nodeType === Node.ELEMENT_NODE);
    },
    text: (root, part) => queryText(root, textMatcher(part.value, part.exact)),
    role: (root, part) => {
      const matches = part.name === undefined ? () => true : textMatcher(part.name, part.exact);
      return [...descendants(root)].filter(
        (element) =>
          roleOf(element) === part.role && ariaStateMatches(element, part) &&
          (part.includeHidden || !hiddenFromAccessibility(element)) && matches(nameOf(element)),
      );
    },
    label: (root, part) => {
      const matches = textMatcher(part.value, part.exact);
      return [...descendants(root)].filter((element) => {
        const labelled = referenced(element, 'aria-labelledby');
        if (labelled.length) return labelled.some((label) => matches(textOf(label)));
        if (element.hasAttribute('aria-label')) return matches(element.getAttribute('aria-label'));
        return [...(element.labels ?? [])].some((label) => matches(textOf(label)));
      });
    },
    attribute: (root, part) => {
      const matches = textMatcher(part.value, part.exact);
      return queryCss(root, `[${CSS.escape(part.name)}]`).filter((element) => matches(element.getAttribute(part.name)));
    },
  };

  function ariaStateMatches(element, { checked, disabled, expanded, level, pressed, selected }) {
    if (checked !== undefined && isChecked(element) !== checked) return false;
    if (disabled !== undefined && isDisabled(element) !== disabled) return false;
    if (expanded !== undefined && element.getAttribute('aria-expanded') !== String(expanded)) return false;
    if (level !== undefined && Number(element.getAttribute('aria-level') ?? /^H(\d)$/.exec(element.nodeName)?.[1]) !== level) return false;
    if (pressed !== undefined && element.getAttribute('aria-pressed') !== String(pressed)) return false;
    if (selected !== undefined && (element.selected ?? element.getAttribute('aria-selected') === 'true') !== selected) return false;
    return true;
  }

  const FILTERS = {
    filter: (elements, part) => {
      const text = part.hasText === undefined ? null : textMatcher(part.hasText);
      const notText = part.hasNotText === undefined ? null : textMatcher(part.hasNotText);
      return elements.filter(
        (element) =>
          (!text || text(textOf(element))) && (!notText || !notText(textOf(element))) &&
          (!part.has || query(part.has, element).length > 0) && (!part.hasNot || query(part.hasNot, element).length === 0) &&
          (part.visible === undefined || isVisible(element) === part.visible),
      );
    },
    nth: (elements, part) => elements.slice(part.index, part.index + 1 || undefined),
    and: (elements, part) => {
      const others = new Set(query(part.other));
      return elements.filter((element) => others.has(element));
    },
    or: (elements, part) => [...new Set([...elements, ...query(part.other)])].sort(documentOrder),
  };

  function query(target, root = document) {
    let roots = [root];
    for (const part of target) {
      if (FILTERS[part.kind]) {
        roots = FILTERS[part.kind](roots, part);
        continue;
      }
      const find = FINDERS[part.kind];
      if (!find) throw new Invalid(`unknown locator "${part.kind}"`);
      const found = roots.length === 1 ? find(roots[0], part) : roots.flatMap((scope) => find(scope, part));
      roots = roots.length === 1 ? found : [...new Set(found)].sort(documentOrder);
    }
    return roots;
  }

  function describe(element) {
    const html = element.cloneNode(false).outerHTML;
    const text = normalize(element.textContent).slice(0, 40);
    const [open] = html.split(/(?<=>)/);
    return text ? `${open}${text}…`.slice(0, 160) : open.slice(0, 160);
  }

  /** The single element a target names, or null while there is none. */
  function one(target) {
    const found = query(target);
    if (found.length > 1) {
      const list = found.slice(0, 5).map((element, i) => `  ${i + 1}) ${describe(element)}`).join('\n');
      throw new Invalid(`strict mode violation: resolved to ${found.length} elements\n${list}`);
    }
    return found[0] ?? null;
  }

  // --- waiting ---

  const WAKE_EVENTS = ['input', 'change', 'focusin', 'focusout', 'transitionend', 'animationend', 'load', 'scroll', 'hashchange', 'popstate'];

  /** Has everything that waits look again. */
  const waiting = new Set();
  const NOTHING_MATCHES = 'no element matches';
  const UNCHANGED = 'nothing changed any more';
  /** What the last attempt ran into: the kind of phase, and what was in the way. */
  let hindrance = [];

  /** Resolves with the first value `attempt` returns as `{ value }`. Until then it returns why not. */
  function until(attempt, timeout, isWatched) {
    return new Promise((resolve, reject) => {
      let reason;
      let queued = false;
      /** What was waited for, and since when. */
      const waits = [];
      let looked = 0;
      let woken = 0;
      let isOver = false;
      const check = () => {
        queued = false;
        // What the attempt did itself, like the events it sent, queued one more.
        if (isOver) return;
        let result;
        hindrance = ['condition'];
        try {
          result = attempt();
        } catch (error) {
          stop();
          return reject(error);
        }
        if (typeof result === 'object') {
          stop();
          const value = result.value ?? null;
          const found = isWatched && (reason !== undefined || isTreeFresh) ? { fresh: value } : { ok: value };
          // What no event announced came about at some time since we last looked.
          if (waits.length) found.waits = [...naming(waits, woken || looked), ['notice', null, woken || looked]];
          return resolve(found);
        }
        reason = result;
        woken = 0;
        looked = performance.now();
        const [kind, detail = null] = reason === NOTHING_MATCHES ? ['find'] : hindrance;
        const last = waits.at(-1);
        if (last?.[0] !== kind || last[1] !== detail) waits.push([kind, detail, looked]);
      };
      const wake = () => {
        if (queued) return;
        queued = true;
        woken = performance.now();
        Promise.resolve().then(check); // unlike `queueMicrotask`, also in a page without scripts
      };
      const observer = new MutationObserver(wake);
      // Covers what no event announces: property changes, layout, and shadow roots.
      const interval = setInterval(check, 50);
      const timer = setTimeout(() => {
        check();
        stop();
        resolve({ timeout: reason, waits });
      }, timeout);
      const stop = () => {
        isOver = true;
        observer.disconnect();
        clearInterval(interval);
        clearTimeout(timer);
        waiting.delete(wake);
        for (const name of WAKE_EVENTS) removeEventListener(name, wake, true);
      };
      observer.observe(document, { attributes: true, characterData: true, childList: true, subtree: true });
      for (const name of WAKE_EVENTS) addEventListener(name, wake, true);
      waiting.add(wake);
      check();
    });
  }

  /** Says which request the page waited for: the last one that was answered right before the wait was over. */
  function naming(waits, end) {
    const [, , began] = waits[0];
    if (end - began < 50) return waits;
    let last;
    for (const entry of performance.getEntriesByType('resource')) {
      const isRequest = entry.initiatorType === 'fetch' || entry.initiatorType === 'xmlhttprequest';
      if (isRequest && entry.responseEnd > began && entry.responseEnd <= end && !(last?.responseEnd > entry.responseEnd)) last = entry;
    }
    if (!last || end - last.responseEnd > 100) return waits;
    const answered = last.responseEnd;
    const since = Math.max(began, last.startTime);
    const { origin, pathname } = new URL(last.name);
    const request = ['request', origin === location.origin ? pathname : origin + pathname, since];
    const before = waits.filter(([, , at]) => at < since);
    const after = waits.filter(([, , at]) => at > answered);
    const [kind, detail] = waits.findLast(([, , at]) => at <= answered);
    return [...before, request, [kind, detail, answered], ...after];
  }

  /** The document and the shadow roots in it. */
  function rootsIn(root) {
    const inner = [...root.querySelectorAll('*')].flatMap((element) => (element.shadowRoot ? rootsIn(element.shadowRoot) : []));
    return [root, ...inner];
  }

  /** Waits until `timeout` is over, and says since when nothing has changed. */
  function rest(timeout) {
    const began = performance.now();
    let last = began;
    const change = () => (last = performance.now());
    const roots = rootsIn(document);
    const observer = new MutationObserver(change);
    for (const root of roots) observer.observe(root, { attributes: true, characterData: true, childList: true, subtree: true });
    for (const name of WAKE_EVENTS) addEventListener(name, change, true);
    return new Promise((resolve) => {
      setTimeout(() => {
        observer.disconnect();
        for (const name of WAKE_EVENTS) removeEventListener(name, change, true);
        for (const { responseEnd } of performance.getEntriesByType('resource')) last = Math.max(last, responseEnd);
        // What goes on in there is not seen from here.
        const isBlind = document.querySelector('iframe, frame, canvas, video') || rootsIn(document).length !== roots.length;
        const isMoving = document.getAnimations().some((animation) => animation.playState === 'running');
        resolve({ ok: null, waits: isBlind || isMoving ? [] : [['sleep', UNCHANGED, last]] });
      }, timeout);
    });
  }

  const OUT_OF_SIGHT = 100;
  const SLOW = self === top ? Infinity : 1000;

  /** Calls `then` when the page is about to be drawn, after what its scripts do for that, or without the time of it at `limit`. */
  function beforeDrawing(then, limit = self === top ? 1000 : OUT_OF_SIGHT) {
    let isOver = false;
    const once = (now) => {
      if (!isOver) then(now);
      isOver = true;
    };
    requestAnimationFrame(once);
    if (limit < Infinity) setTimeout(once, limit);
  }

  /**
   * Calls `then` with where `element` is in one picture and the next, until it answers that it has seen enough. A page that is slow
   * to draw moves nothing meanwhile, so only pictures count. A frame has none while it is out of sight, so there time counts too.
   */
  function inPictures(element, then) {
    const next = (before, limit) =>
      beforeDrawing((now) => {
        const place = placeOf(element);
        if (!then(place, before)) next(place, now === undefined ? limit : SLOW);
      }, limit);
    next(undefined, self === top ? SLOW : OUT_OF_SIGHT);
  }

  /** Calls `then` once what the page is like now is on the screen, and has had its effects. */
  function whenDrawn(then) {
    beforeDrawing(() => setTimeout(then));
  }

  /** The page was waited for once already, and went on loading. */
  let areFontsSlow = false;

  /** Elements came or went since the page was drawn. */
  let isTreeFresh = false;
  /** Those that came. */
  const added = new Set();
  new MutationObserver((changes) => {
    for (const { addedNodes } of changes) for (const node of addedNodes) added.add(node);
    if (isStartingUp()) noteReplaced(changes);
    if (isTreeFresh) return;
    isTreeFresh = true;
    whenDrawn(() => {
      isTreeFresh = false;
      added.clear();
    });
  }).observe(document, { childList: true, subtree: true });

  /** Pages that come to life may build a part of themselves again and again, each time with other elements. */
  const STARTS_FOR = 1500;
  const REPLACED_FOR = 200;
  /** When an element came in the place of another. */
  const replaced = new WeakMap();

  function isStartingUp() {
    const loaded = performance.getEntriesByType('navigation')[0]?.loadEventEnd;
    return !loaded || performance.now() - loaded < STARTS_FOR;
  }

  function noteReplaced(changes) {
    const isElement = (node) => node.nodeType === Node.ELEMENT_NODE;
    const left = new Set(changes.filter(({ removedNodes }) => [...removedNodes].some(isElement)).map(({ target }) => target));
    if (!left.size) return;
    for (const { target, addedNodes } of changes) {
      if (left.has(target)) for (const node of addedNodes) if (isElement(node)) replaced.set(node, performance.now());
    }
  }

  /** Whether an element may be replaced again right away, and with it what a click on it opens. */
  function isForNow(element) {
    for (let node = element; node; node = node.parentNode ?? node.host) {
      if (performance.now() - replaced.get(node) < REPLACED_FOR) return true;
    }
    return false;
  }

  /** Does `attempt` once the element is there and was drawn: pages often give it its value and its listeners only then. */
  async function onceDrawn(target, attempt, timeout, needsVisible = false) {
    const end = performance.now() + timeout;
    let attempts = 0;
    let element;
    const found = await until(() => {
      attempts++;
      element = one(target);
      if (!element) return 'no element matches';
      if (needsVisible && !isVisible(controlOf(element))) return `${describe(controlOf(element))} is not visible`;
      hindrance = ['notice', 'another in its place'];
      return isForNow(element) ? `${describe(element)} was just replaced` : { value: null };
    }, timeout);
    if (!('ok' in found)) return found;
    if (attempts > 1 || [...added].some((node) => node.contains(element))) await new Promise(whenDrawn);
    return until(attempt, Math.max(end - performance.now(), 0));
  }

  // --- pointer actions ---

  /** Changes of these leave an element where it is. */
  const STILL = /^(opacity|boxShadow|textShadow|fill|stroke|(background|outline).*|.*Color|color)$/;

  function leavesInPlace(animation) {
    const { offset, computedOffset, easing, composite, ...changed } = Object.assign({}, ...(animation.effect?.getKeyframes() ?? []));
    return Object.keys(changed).every((property) => STILL.test(property));
  }

  function moves(animation) {
    if (animation.playState !== 'running' || !Number.isFinite(animation.effect?.getComputedTiming().endTime)) return false;
    return !leavesInPlace(animation);
  }

  /** Where an element that an animation runs on was last. */
  const places = new WeakMap();

  /** An element still being moved by an animation would be missed. */
  function isMoving(element) {
    for (let node = element; node; node = parentOf(node)) {
      const running = node.getAnimations().find(moves);
      if (!running) continue;
      const place = placeOf(element);
      const hasMoved = place !== (places.get(element) ?? place);
      places.set(element, place);
      const name = running.transitionProperty ?? running.animationName ?? 'an animation';
      // Only an element that changes its place keeps us waiting. For any other we wait to be sure.
      hindrance = hasMoved ? ['still', name] : ['notice', name];
      return true;
    }
    return false;
  }

  function placeOf(element) {
    const { x, y, width, height } = element.getBoundingClientRect();
    return `${x} ${y} ${width} ${height}`;
  }

  /** The elements being looked at, with where they stood still. */
  const looks = new WeakMap();

  /** Whether the page changed since the last picture, and how often of its own accord: what a script moves does for each one. */
  let isCalm = true;
  let stirs = 0;
  /** How many pictures without a change are still to come. */
  let left = 0;
  function change() {
    if (isAnswering) return watch(1);
    stirs++;
    // A timer may leave a picture out.
    watch(2);
  }
  function watch(pictures) {
    left = Math.max(left, pictures);
    if (!isCalm) return;
    isCalm = false;
    const look = (before) =>
      whenDrawn(() => {
        if (stirs !== before) return look(stirs);
        if (--left > 0) return look(stirs);
        isCalm = true;
        for (const wake of waiting) wake();
      });
    look(stirs);
  }

  /** What changes in the same turn as an input is the answer to it. */
  let isAnswering = false;
  const turn = new MessageChannel();
  turn.port1.onmessage = () => (isAnswering = false);
  function answer({ type }) {
    if (!isAnswering) {
      turn.port2.postMessage(null);
      // A picture may come before the message. This is asked for before the page's own.
      requestAnimationFrame(() => (isAnswering = false));
    }
    isAnswering = true;
    // A timer that a click starts may first move something after the next picture.
    if (type !== 'pointermove') watch(PRESS_EVENTS.includes(type) ? 2 : 1);
  }
  const INPUT_EVENTS = ['pointermove', 'pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'keydown', 'keypress', 'keyup', 'input', 'change', 'focusin', 'focusout'];
  for (const name of INPUT_EVENTS) addEventListener(name, answer, true);
  for (const name of WAKE_EVENTS) if (!INPUT_EVENTS.includes(name)) addEventListener(name, change, true);
  new MutationObserver(change).observe(document, { attributes: true, characterData: true, childList: true, subtree: true });

  /** Whether nothing on the page can be moving. Changes in a shadow root are not told, and animations change nothing. */
  function isAtRest() {
    if (!isCalm || document.getAnimations().some((animation) => animation.playState === 'running' && !leavesInPlace(animation))) return false;
    return ![...document.querySelectorAll('*')].some((element) => element.shadowRoot);
  }

  /**
   * Whether nothing moves an element: scripts and neighbors do too, not only animations. If the page keeps changing, it has to be
   * in the same place in two pictures, one after the other: what has just begun to move is still where it was in the first. What
   * waits looks again once it is known.
   */
  function stoodStill(element) {
    if (isAtRest()) return true;
    const known = looks.get(element);
    hindrance = known?.hasMoved ? ['still'] : ['notice', 'drawing'];
    if (known) return known.place === placeOf(element);
    const look = {};
    looks.set(element, look);
    inPictures(element, (place, before) => {
      if (place === before) {
        look.place = place;
        for (const wake of waiting) wake();
        setTimeout(() => looks.delete(element));
        return true;
      }
      if (before === undefined || waiting.size > 0) {
        look.hasMoved = before !== undefined;
        return false;
      }
      looks.delete(element);
      return true;
    });
    return false;
  }

  function hitTest(point) {
    let hit = document.elementFromPoint(point.x, point.y);
    while (hit?.shadowRoot) {
      const inner = hit.shadowRoot.elementFromPoint(point.x, point.y);
      if (!inner || inner === hit) break;
      hit = inner;
    }
    return hit;
  }

  /** Apps that draw themselves lay elements over a canvas that say what is there, and leave the pointer to the canvas. */
  function isDrawnBy(hit, element) {
    return hit instanceof HTMLCanvasElement && getComputedStyle(element).pointerEvents === 'none';
  }

  function accepts(element, hit) {
    if (!takesText(element)) element = element.closest('button, [role=button], a, [role=link]') ?? element;
    for (let node = hit; node; node = parentOf(node)) if (node === element) return true;
    return hit?.closest('label')?.control === element || isDrawnBy(hit, element);
  }

  /** With `display: contents` an element has no box of its own: the first thing inside that has one, an element or the range of a text. */
  function drawnOf(element) {
    if (element.getClientRects().length || getComputedStyle(element).display !== 'contents') return element;
    const assigned = element.nodeName === 'SLOT' ? element.assignedNodes() : [];
    for (const node of assigned.length ? assigned : (element.shadowRoot ?? element).childNodes) {
      if (node.nodeType !== Node.ELEMENT_NODE && node.nodeType !== Node.TEXT_NODE) continue;
      const drawn = node.nodeType === Node.TEXT_NODE ? rangeOf(node) : drawnOf(node);
      if (boxesOf(drawn).length) return drawn;
    }
    return element;
  }

  /** What can be scrolled to in place of `drawn`: a text cannot, what it stands in can. */
  function holderOf(drawn, element) {
    let holder = drawn instanceof Range ? parentOf(element) : drawn;
    while (!holder.getClientRects().length && parentOf(holder)) holder = parentOf(holder);
    return holder;
  }

  const isOutside = ({ x, y }) => x < 0 || y < 0 || x >= innerWidth || y >= innerHeight;

  function reachablePoint(element, position) {
    const drawn = drawnOf(element);
    const center = () => {
      if (position) {
        const box = element.getBoundingClientRect();
        return { x: box.left + element.clientLeft + position.x, y: box.top + element.clientTop + position.y };
      }
      const box = boxesOf(drawn)[0] ?? drawn.getBoundingClientRect();
      return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
    };
    let point = center();
    const outside = isOutside(point);
    if (!outside && accepts(element, hitTest(point))) return point;
    // What covers it may stay where it is on the screen, so each place on the screen is tried, as Playwright does.
    for (const place of [...(outside ? ['center'] : []), 'end', 'center', 'start', 'center']) {
      holderOf(drawn, element).scrollIntoView({ block: place, inline: place, behavior: 'instant' });
      point = center();
      if (accepts(element, hitTest(point))) break;
    }
    return point;
  }

  /** What lies over `element` where the pointer would land, looked at without scrolling to it. */
  function coverOf(element) {
    if (!isVisible(element)) return null;
    const drawn = drawnOf(element);
    const box = boxesOf(drawn)[0] ?? drawn.getBoundingClientRect();
    const point = { x: box.left + box.width / 2, y: box.top + box.height / 2 };
    const hit = isOutside(point) ? null : hitTest(point);
    return hit && !accepts(element, hit) ? `${describe(element)} is covered by ${describe(hit)}` : null;
  }

  /** An element without its texts and values, which a test may have typed. */
  function nameless(element) {
    const classes = [...element.classList].map((name) => `.${name}`).join('');
    return `${element.localName}${element.id && `#${element.id}`}${classes}`.slice(0, 80);
  }

  /** Since when a forced action finds its element outside of the window. A menu that opens may be there for a moment, until its place is known. */
  const strayed = new WeakMap();
  const STRAYS_FOR = 1000;

  function aimAt({ target, position, force, enabled }, isFirstLook) {
    const element = one(target);
    if (!element) return 'no element matches';
    if (force) {
      if (!isVisible(element)) throw new Invalid(`${describe(element)} is not visible`);
      const point = reachablePoint(element, position);
      if (!isOutside(point)) {
        strayed.delete(element);
        return { element, point };
      }
      if (!strayed.has(element)) strayed.set(element, performance.now());
      const said = `${describe(element)} is outside of the window`;
      if (performance.now() - strayed.get(element) < STRAYS_FOR) return said;
      strayed.delete(element);
      throw new Invalid(said);
    }
    hindrance = ['visible'];
    if (!isVisible(element)) return `${describe(element)} is not visible`;
    hindrance = ['enabled'];
    if (enabled && isDisabled(controlOf(element))) return `${describe(element)} is disabled`;
    hindrance = ['notice', 'another in its place'];
    if (isForNow(element)) return `${describe(element)} was just replaced`;
    if (isMoving(element)) return `${describe(element)} is still moving`;
    const point = reachablePoint(element, position);
    const isStill = stoodStill(element);
    const unsure = hindrance;
    const hit = hitTest(point);
    hindrance = ['covered', hit && nameless(hit)];
    if (!accepts(element, hit)) return `${describe(element)} is covered by ${hit ? describe(hit) : 'nothing (outside the viewport)'}`;
    hindrance = unsure;
    if (!isStill && !isFirstLook) return `${describe(element)} is still moving`;
    return { element, point };
  }

  const settled = new WeakMap();

  /** The browser sends clicks to another process by what is on the screen, so a frame that moved has to be drawn first. */
  async function settleFor(owner) {
    const { x, y } = owner.getBoundingClientRect();
    const place = `${x} ${y}`;
    if (settled.get(owner) === place) return;
    for (let frames = 0; frames < 2; frames++) await new Promise(requestAnimationFrame);
    settled.set(owner, place);
  }

  /** Where a point of the document in the frame `owner` is in ours: `{ Ok }`, or `{ Err }` with why it cannot be reached. */
  async function outwards(owner, point, force, isForeign) {
    const place = () => {
      const box = owner.getBoundingClientRect();
      const [across, down] = [box.width / owner.offsetWidth || 1, box.height / owner.offsetHeight || 1];
      const style = getComputedStyle(owner);
      return {
        x: box.left + (owner.clientLeft + parseFloat(style.paddingLeft) + point.x) * across,
        y: box.top + (owner.clientTop + parseFloat(style.paddingTop) + point.y) * down,
      };
    };
    let here = place();
    if (force) return { Ok: here };
    if (isMoving(owner)) return { Err: `${describe(owner)} is still moving` };
    let hit = hitTest(here);
    if (hit !== owner) {
      owner.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
      here = place();
      hit = hitTest(here);
    }
    const places = new Promise((resolve) => inPictures(owner, (place, before) => before !== undefined && (resolve([before, place]), true)));
    if (isForeign) await settleFor(owner);
    const [first, second] = await places;
    if (first !== second || second !== placeOf(owner)) return { Err: `${describe(owner)} is still moving` };
    if (hit !== owner) return { Err: `${describe(owner)} is covered by ${hit ? describe(hit) : 'nothing (outside the viewport)'}` };
    return { Ok: here };
  }

  const PRESS_EVENTS = ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'auxclick', 'dblclick', 'contextmenu'];
  let press = null;
  let dragging = null;

  function guard(event) {
    if (!press || !event.isTrusted) return;
    press.landed ??= accepts(press.element, event.composedPath()[0]);
    if (press.landed) return;
    event.preventDefault();
    event.stopImmediatePropagation();
  }
  for (const name of PRESS_EVENTS) addEventListener(name, guard, { capture: true, passive: false });

  // --- pictures ---

  /** What to undo once a picture is taken. */
  const restored = [];
  const restore = () => {
    for (const undo of restored.splice(0)) undo();
  };

  /** Ends what is animated under `root`, and what starts to be. Endless ones begin anew later. */
  function stopAnimations(root) {
    const endless = new Set();
    const stop = () => {
      for (const animation of root.getAnimations()) {
        if (!animation.effect || animation.playbackRate === 0 || endless.has(animation)) continue;
        if (globalThis.ScrollTimeline && animation.timeline instanceof ScrollTimeline) continue;
        if (Number.isFinite(animation.effect.getComputedTiming().endTime)) {
          animation.finish();
        } else {
          animation.cancel();
          endless.add(animation);
        }
      }
    };
    stop();
    for (const event of ['transitionrun', 'animationstart']) root.addEventListener(event, stop);
    restored.push(() => {
      for (const event of ['transitionrun', 'animationstart']) root.removeEventListener(event, stop);
      for (const animation of endless) animation.play();
    });
  }

  // --- the caret ---


  /** Something got the focus since the page was drawn, by a test or by the page itself. */
  let isFocusFresh = false;
  addEventListener('focusin', () => {
    isFocusFresh = true;
    whenDrawn(() => (isFocusFresh = false));
  }, { capture: true, passive: true });

  // --- expectations ---

  const textEquals = (pattern, options) => {
    if (isRegex(pattern)) {
      const regex = toRegex(pattern);
      return (text) => regex.test(text);
    }
    const fold = (text) => (options.ignoreCase ? text.toLowerCase() : text);
    const wanted = fold(options.raw ? pattern : normalize(pattern));
    return options.contain ? (text) => fold(normalize(text)).includes(wanted) : (text) => fold(options.raw ? text : normalize(text)) === wanted;
  };

  /** Compares lists in order; with `contain`, expected items may skip over received ones. */
  function listMatches(received, expected, options) {
    if (!options.contain) return received.length === expected.length && expected.every((pattern, i) => textEquals(pattern, options)(received[i]));
    let next = 0;
    for (const text of received) if (next < expected.length && textEquals(expected[next], options)(text)) next++;
    return next === expected.length;
  }

  const onText = (read, extra = {}) => (elements, { expected, options = {} }) => {
    const settings = { ...options, ...extra };
    if (Array.isArray(expected)) {
      const received = elements.map((element) => read(element));
      return { pass: listMatches(received, expected, settings), received };
    }
    return onOne((element) => {
      const received = read(element);
      return { pass: received !== null && textEquals(expected, settings)(received), received };
    })(elements);
  };
  const onTextOrShown = (extra) => (elements, check) =>
    onText(check.options?.useInnerText ? (element) => element.innerText ?? '' : (element) => textOf(element), extra)(elements, check);
  const onOne = (test) => (elements, check) => {
    if (elements.length > 1) throw new Invalid(`strict mode violation: resolved to ${elements.length} elements\n${elements.slice(0, 5).map((e, i) => `  ${i + 1}) ${describe(e)}`).join('\n')}`);
    if (!elements.length) return { pass: false, received: '<no element>', missing: true };
    return test(elements[0], check);
  };
  const state = (test, yes, no) =>
    onOne((element, { options = {} }) => {
      const pass = test(element) !== (options.inverted ?? false);
      return { pass, received: test(element) ? yes : no };
    });
  const absent = (test) => (elements, check) => (elements.length ? test(elements, check) : { pass: true, received: '<no element>' });

  const CHECKS = {
    toBeAttached: (elements, { options = {} }) => ({ pass: elements.length > 0 !== (options.inverted ?? false), received: elements.length ? 'attached' : 'detached' }),
    toBeChecked: state((e) => isChecked(controlOf(e)), 'checked', 'unchecked'),
    toBeDisabled: state((e) => isDisabled(controlOf(e)), 'disabled', 'enabled'),
    toBeEditable: state((e) => isEditable(controlOf(e)), 'editable', 'readonly'),
    toBeEmpty: onOne((element) => {
      const text = 'value' in element && element.nodeName !== 'LI' ? element.value : normalize(element.textContent);
      return { pass: !text, received: text };
    }),
    toBeEnabled: state((e) => !isDisabled(controlOf(e)), 'enabled', 'disabled'),
    toBeFocused: state((e) => e.getRootNode().activeElement === e, 'focused', 'inactive'),
    toBeHidden: absent(state((e) => !isVisible(e), 'hidden', 'visible')),
    toBeInViewport: onOne((element, { options = {} }) => {
      const box = element.getBoundingClientRect();
      const seen = (from, to, size) => Math.max(0, Math.min(to, size) - Math.max(from, 0));
      const area = seen(box.left, box.right, innerWidth) * seen(box.top, box.bottom, innerHeight);
      const ratio = box.width * box.height ? area / (box.width * box.height) : 0;
      return { pass: ratio > 0 && ratio >= (options.ratio ?? 0), received: `viewport ratio ${ratio.toFixed(2)}` };
    }),
    toBeVisible: (elements, check) => (elements.length || !check.options?.inverted ? state(isVisible, 'visible', 'hidden')(elements, check) : { pass: true, received: '<no element>' }),
    toContainText: onTextOrShown({ contain: true }),
    toContainClass: (elements, { expected }) => {
      const has = (element, wanted) => normalize(wanted).split(' ').every((name) => element.classList.contains(name));
      if (!Array.isArray(expected)) return onOne((e) => ({ pass: has(e, expected), received: e.className }))(elements);
      const pass = elements.length === expected.length && elements.every((element, at) => has(element, expected[at]));
      return { pass, received: elements.map((element) => element.className) };
    },
    toHaveAccessibleDescription: onText(descriptionOf),
    toHaveAccessibleErrorMessage: onText(complaintOf),
    toHaveAccessibleName: onText(nameOf),
    toHaveAttribute: (elements, check) =>
      check.expected === undefined
        ? onOne((e) => ({ pass: e.hasAttribute(check.name), received: e.getAttribute(check.name) }))(elements)
        : onText((e) => e.getAttribute(check.name), { raw: true })(elements, check),
    toHaveClass: onText((e) => normalize(e.getAttribute('class')), {}),
    toHaveCount: (elements, { expected }) => ({ pass: elements.length === expected, received: elements.length }),
    toHaveCSS: (elements, check) => onText((e) => getComputedStyle(e).getPropertyValue(check.name))(elements, check),
    toHaveId: onText((e) => e.id, { raw: true }),
    toHaveRole: onOne((element, { expected }) => ({ pass: roleOf(element) === expected, received: roleOf(element) })),
    toHaveText: onTextOrShown(),
    toHaveValue: onText((e) => controlOf(e).value ?? null, { raw: true }),
    toHaveValues: onOne((element, { expected }) => {
      const select = controlOf(element);
      if (!select.multiple) throw new Invalid('Not a select element with a multiple attribute');
      const received = [...select.selectedOptions].map((option) => option.value);
      return { pass: listMatches(received, expected, { raw: true }), received };
    }),
    toMatchAriaSnapshot: onOne((element, { expected }) => {
      const received = ariaTree(element).items;
      return { pass: ariaContains(received, parseAria(expected)), received: renderAria(received) };
    }),
  };
  const PAGE_CHECKS = {
    toHaveTitle: ({ expected }) => ({ pass: textEquals(expected, {})(document.title), received: document.title }),
    toHaveURL: ({ expected, options = {} }) => ({ pass: textEquals(expected, { ...options, raw: true })(location.href), received: location.href }),
  };

  // --- aria snapshots ---

  // In the order they are shown.
  const STATES = {
    checked: ['checkbox', 'menuitemcheckbox', 'menuitemradio', 'option', 'radio', 'switch', 'treeitem'],
    disabled: null,
    expanded: ['application', 'button', 'checkbox', 'combobox', 'gridcell', 'link', 'listbox', 'menuitem', 'row', 'rowheader', 'tab', 'treeitem'],
    active: null,
    invalid: ['application', 'checkbox', 'columnheader', 'combobox', 'gridcell', 'listbox', 'radiogroup', 'rowheader', 'searchbox', 'slider', 'spinbutton', 'switch', 'textbox', 'tree', 'treegrid'],
    level: ['heading', 'listitem', 'row', 'treeitem'],
    pressed: ['button'],
    required: ['checkbox', 'columnheader', 'combobox', 'gridcell', 'listbox', 'radiogroup', 'rowheader', 'searchbox', 'spinbutton', 'switch', 'textbox', 'tree', 'treegrid'],
    selected: ['columnheader', 'gridcell', 'option', 'row', 'rowheader', 'tab', 'treeitem'],
    'aria-hidden': null,
  };
  const threeWay = (value) => (value === 'mixed' ? 'mixed' : value === 'true');

  function stateOf(element, role, state) {
    if (STATES[state] && !STATES[state].includes(role)) return undefined;
    switch (state) {
      case 'checked': return element.indeterminate || element.getAttribute('aria-checked') === 'mixed' ? 'mixed' : isChecked(element);
      case 'disabled': return isDisabled(element);
      case 'expanded': {
        if (element.nodeName === 'DETAILS') return element.open;
        const expanded = element.getAttribute('aria-expanded');
        return expanded === null ? undefined : expanded === 'true';
      }
      case 'invalid': {
        const invalid = element.getAttribute('aria-invalid')?.trim().toLowerCase();
        return !invalid || invalid === 'false' ? undefined : ['grammar', 'spelling'].includes(invalid) ? invalid : true;
      }
      case 'level': return Number(/^H(\d)$/.exec(element.nodeName)?.[1] ?? element.getAttribute('aria-level')) || undefined;
      case 'pressed': return threeWay(element.getAttribute('aria-pressed'));
      case 'required': return (['INPUT', 'TEXTAREA', 'SELECT'].includes(element.nodeName) && element.required) || element.getAttribute('aria-required') === 'true';
      case 'selected': return element.nodeName === 'OPTION' ? element.selected : element.getAttribute('aria-selected') === 'true';
    }
  }

  const generated = (element, place) => {
    const { content, display } = getComputedStyle(element, place);
    const text = /^"(.*)"$/s.exec(content)?.[1].replace(/\\(.)/gs, '$1') ?? '';
    return display === 'inline' ? text : ` ${text} `;
  };

  /** What agents call elements by, and the element each stands for since the last look. */
  const nicknames = new WeakMap();
  let pointedOut = new Map();
  /** What the references of this document start with, once agents were shown it. */
  let ownPrefix;
  let nicknamed = 0;

  function nicknameOf(element, role, name) {
    const known = nicknames.get(element);
    if (known?.role === role && known.name === name) return known.ref;
    const ref = `e${++nicknamed}`;
    nicknames.set(element, { role, name, ref });
    return ref;
  }

  const withoutData = (url) => url.replace(/^(data:[^,]*,).*/s, '$1\u2026');

  /** The shortest address that leads to the same place from here. */
  function shortened(href) {
    const base = document.baseURI;
    if (!URL.canParse(href, base)) return href;
    const url = new URL(href, base);
    const leadsThere = (short) => URL.canParse(short, base) && new URL(short, base).href === url.href;
    const ways = [];
    if (url.href.startsWith(base)) ways.push(url.href.slice(base.length));
    if (url.origin === new URL(base).origin) ways.push(url.pathname + url.search + url.hash);
    return ways.find(leadsThere) ?? url.href;
  }

  function isRendered(text) {
    const parent = text.parentElement;
    if (!parent) return true;
    return !(parent.nodeName === 'DETAILS' && !parent.open) && !(parent.nodeName === 'OPTION' && normalize(parent.getAttribute('label')));
  }

  /**
   * What an element shows to people who cannot see it: nested items, and texts in between.
   * Agents also get what can only be seen, and references to what they can use.
   */
  function ariaTree(root, forAgents = false) {
    const seen = new Set();
    const pointed = new Map();
    const collect = (node, into, isShown) => {
      if (seen.has(node)) return;
      seen.add(node);
      if (node.nodeType === Node.TEXT_NODE) {
        if (isShown && isRendered(node)) into.push(node.data);
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE) return;
      const style = getComputedStyle(node);
      isShown = !hiddenFromAccessibility(node) || (forAgents && isVisible(node));
      if (!isShown && (!forAgents || style.display === 'none')) return;
      const item = isShown ? itemOf(node, style, forAgents) : null;
      if (item) {
        into.push(item);
        if (item.ref) pointed.set(item.ref, node);
      }
      const inside = item ? item.children : into;
      const isApart = style.display !== 'inline' || node.nodeName === 'BR';
      if (isApart) inside.push(' ');
      inside.push(generated(node, '::before'));
      if (['INPUT', 'TEXTAREA'].includes(node.nodeName)) {
        if (!['checkbox', 'radio', 'file'].includes(node.type)) inside.push(node.value);
      } else {
        const nodes = node.nodeName === 'SLOT' && node.assignedNodes().length ? node.assignedNodes() : (node.shadowRoot ?? node).childNodes;
        for (const child of nodes) if (node.nodeName === 'SLOT' || !child.assignedSlot || node.shadowRoot) collect(child, inside, isShown);
      }
      for (const owned of referenced(node, 'aria-owns')) collect(owned, inside, isShown);
      inside.push(generated(node, '::after'));
      if (isApart) inside.push(' ');
      if (!item) return;
      item.children = joinTexts(item.children);
      // The name says it already.
      if (item.children.length === 1 && item.children[0] === item.name) item.children = [];
    };
    const found = [];
    collect(root, found, true);
    const items = joinTexts(found);
    return { items: forAgents ? trimmed(items, new Map([...pointed].map(([ref, element]) => [element, ref]))) : items, pointed };
  }

  function itemOf(element, style, forAgents) {
    const isFrame = ['IFRAME', 'FRAME'].includes(element.nodeName);
    const role = isFrame ? 'iframe' : (roleOf(element) ?? (forAgents ? 'generic' : null));
    if (!role || role === 'presentation') return null;
    const isOneText = element.childNodes.length === 1 && element.firstChild.nodeType === Node.TEXT_NODE;
    if (role === 'generic' && style.display === 'inline' && isOneText) return null;
    const naming = new Set();
    const name = isFrame || hiddenFromAccessibility(element) ? '' : nameOf(element, undefined, element, naming);
    const item = { role, name, states: {}, props: {}, children: [], element, naming };
    if (!isFrame) for (const state of Object.keys(STATES)) item.states[state] = stateOf(element, role, state);
    if (role === 'link' && element.hasAttribute('href')) {
      const href = element.getAttribute('href');
      item.props.url = withoutData(forAgents ? shortened(href) : href);
    }
    if (role === 'textbox' && element.placeholder && element.placeholder !== name) item.props.placeholder = element.placeholder;
    if (!forAgents) return item;
    if (document.activeElement === element && document.hasFocus()) item.states.active = true;
    if (element.getAttribute('aria-hidden')?.toLowerCase() === 'true') item.states['aria-hidden'] = true;
    if (isFrame || (isVisible(element) && style.pointerEvents !== 'none')) {
      item.ref = nicknameOf(element, role, name);
      item.isPointedAt = style.cursor === 'pointer';
    }
    return item;
  }

  const NAMES_TELL_APART = new Set([
    'alertdialog', 'application', 'banner', 'columnheader', 'complementary', 'contentinfo', 'dialog', 'document', 'figure', 'form', 'grid', 'group',
    'listbox', 'main', 'menu', 'menubar', 'navigation', 'radiogroup', 'region', 'rowheader', 'search', 'table', 'tablist', 'tabpanel', 'toolbar',
    'tree', 'treegrid',
  ]);

  /** Leaves out what an agent learns nothing from. `refs` knows the reference of each element. */
  function trimmed(items, refs) {
    const isText = (child) => typeof child === 'string';
    const isPlain = (item) => item.role === 'generic' && !Object.keys(item.props).length;
    // Texts that were part of a name, and are not shown on their own so far.
    const untold = new Set();
    const sourcesOf = (item) => (item.ref ? [...item.naming].map((element) => refs.get(element)).filter((ref) => ref && ref !== item.ref) : []);
    const visit = (parent, above) => {
      const inner = [...above, parent];
      parent.children = parent.children.flatMap((item) => {
        if (isText(item)) return [item];
        const sources = sourcesOf(item);
        sources.forEach((ref) => untold.add(ref));
        if (item.ref && !(item.role === 'generic' && item.children.every(isText))) untold.delete(item.ref);
        visit(item, inner);
        const isClickable = item.ref && item.isPointedAt && !inner.some((outer) => outer.ref && outer.isPointedAt);
        if (item.role === 'img' && !item.name && !item.children.length && !isClickable) return [];
        if (sources.length) {
          if (!NAMES_TELL_APART.has(item.role) && !sources.some((ref) => untold.has(ref))) item.name = '';
          else sources.forEach((ref) => untold.delete(ref));
        }
        const [only] = item.children.length === 1 ? item.children : [];
        if (only && !isText(only) && isPlain(item) && isPlain(only) && !only.name && !only.states.active) {
          if (only.children.length === 1 && isText(only.children[0])) item.children = [only.children[0]];
        }
        if (parent.name && isPlain(item) && !item.states.active) {
          const text = item.name ? !item.children.length && item.name : item.children.length === 1 && isText(item.children[0]) && item.children[0];
          if (text === parent.name) {
            if (item.ref) untold.add(item.ref);
            return [];
          }
        }
        const isWrapper = item.role === 'generic' && !item.name && item.children.length < 2 && item.children.every((child) => child.ref);
        return isWrapper && (item.children.length || !isClickable) ? item.children : [item];
      });
      return parent.children;
    };
    return visit({ role: 'fragment', name: '', children: items, states: {}, props: {} }, []);
  }

  /** Makes one text of those side by side. */
  function joinTexts(children) {
    const joined = [];
    let text = '';
    const finish = () => {
      if (normalize(text)) joined.push(normalize(text));
      text = '';
    };
    for (const child of children) {
      if (typeof child === 'string') text += child;
      else {
        finish();
        joined.push(child);
      }
    }
    finish();
    return joined;
  }

  // Texts that YAML would take for something else.
  const NOT_PLAIN =
    /^$|^\s|\s$|^[-&*\],?!>|@"'#%[]|[{}`\0-\x08\x0b-\x1f\x7f-\x9f\n]|:(\s|$)|\s#|^(y|n|yes|no|true|false|on|off|null|~|[-+]?\.(inf|nan))$/i;
  const needsQuotes = (text) => NOT_PLAIN.test(text) || !Number.isNaN(Number(text));
  const inYaml = (text) => (needsQuotes(text) ? JSON.stringify(text) : text);

  /** Everything shown of an item, in the words of the JSON. */
  function* detailsOf(item, { boxes, prefix, isInPointed }) {
    for (const state of Object.keys(STATES)) if (item.states[state]) yield [state, item.states[state]];
    if (item.ref) yield ['ref', prefix + item.ref];
    if (item.ref && item.isPointedAt && !isInPointed) yield ['cursor', 'pointer'];
    if (boxes) {
      const { x, y, width, height } = item.element.getBoundingClientRect();
      yield ['box', { x: Math.round(x), y: Math.round(y), width: Math.round(width), height: Math.round(height) }];
    }
  }

  /** The children to show below an item, and how. A text of its own is part of the item. */
  function below(item, depth, look) {
    const isCut = look.limit && depth === look.limit && !(item.children.length === 1 && typeof item.children[0] === 'string');
    return [isCut ? [] : item.children, { ...look, isInPointed: look.isInPointed || (item.ref !== undefined && item.isPointedAt) }];
  }

  function renderAria(items, look = {}, depth = 0) {
    const lines = [];
    for (const item of items) {
      const indent = '  '.repeat(depth);
      if (typeof item === 'string') {
        lines.push(`${indent}- text: ${inYaml(item)}`);
        continue;
      }
      let key = item.role + (item.name && item.name.length <= 900 ? ` ${JSON.stringify(item.name)}` : '');
      for (const [detail, value] of detailsOf(item, look)) {
        key += value === true ? ` [${detail}]` : ` [${detail}=${detail === 'box' ? Object.values(value) : value}]`;
      }
      if (needsQuotes(key)) key = `'${key.replaceAll("'", "''")}'`;
      const [children, inside] = below(item, depth, look);
      const props = Object.entries(item.props).map(([name, value]) => `${indent}  - /${name}: ${inYaml(value)}`);
      if (!props.length && !children.length) lines.push(`${indent}- ${key}`);
      else if (!props.length && children.length === 1 && typeof children[0] === 'string') lines.push(`${indent}- ${key}: ${inYaml(children[0])}`);
      else lines.push(`${indent}- ${key}:`, ...props, ...(children.length ? [renderAria(children, inside, depth + 1)] : []));
    }
    return lines.join('\n');
  }

  function ariaJson(items, look, depth = 0) {
    return items.map((item) => {
      if (typeof item === 'string') return depth ? item : { role: 'text', text: item };
      const shown = { role: item.role, ...(item.name && { name: item.name }) };
      for (const [detail, value] of detailsOf(item, look)) shown[detail === 'aria-hidden' ? 'ariaHidden' : detail] = value;
      Object.assign(shown, item.props);
      const [children, inside] = below(item, depth, look);
      if (children.length === 1 && typeof children[0] === 'string') shown.text = children[0];
      else if (children.length) shown.children = ariaJson(children, inside, depth + 1);
      return shown;
    });
  }

  /** What `ariaSnapshot` shows, and the frames in it with how deep they are, for somebody else to look into. */
  function lookAt(element, { mode, depth: limit, boxes, json, prefix }) {
    const { items, pointed } = ariaTree(element, mode === 'ai');
    pointedOut = pointed;
    if (mode === 'ai') prefix = ownPrefix ??= prefix;
    const frames = [];
    const find = (items, depth) => {
      for (const item of items) {
        if (item.role === 'iframe' && item.ref) frames.push([item.ref, depth]);
        if (typeof item !== 'string' && !(limit && depth === limit)) find(item.children, depth + 1);
      }
    };
    find(items, 0);
    const look = { limit, boxes, prefix };
    return { shown: json ? ariaJson(items, look) : renderAria(items, look), base: document.baseURI, prefix, frames };
  }

  const fromYaml = (text) => {
    if (text.startsWith('"')) return JSON.parse(text);
    return /^'.*'$/s.test(text) ? text.slice(1, -1).replaceAll("''", "'") : text;
  };
  const ariaPattern = (text) => (/^\/.+\/$/s.test(text) ? { regex: text.slice(1, -1), flags: '' } : text);

  /** Reads `role "name" [state]` or `/property`. */
  function parseAriaKey(key, line) {
    const parsed = /^(\/?[\w-]+)(?:\s+("(?:[^"\\]|\\.)*"|\/(?:[^/\\]|\\.)+\/))?((?:\s*\[[^\]]*\])*)$/.exec(key);
    if (!parsed) throw new Invalid(`cannot read this aria snapshot line: ${line}`);
    const [, role, name, states] = parsed;
    const item = { role, name: name && (name.startsWith('"') ? JSON.parse(name) : ariaPattern(name)), states: {}, props: {}, children: [] };
    for (const [, state, value] of states.matchAll(/\[\s*([\w-]+)\s*(?:=\s*"?([\w-]+)"?\s*)?\]/g)) {
      if (!(state in STATES)) throw new Invalid(`unknown state [${state}] in this aria snapshot line: ${line}`);
      item.states[state] = value === undefined || value === 'true' ? true : value === 'false' ? false : value === 'mixed' ? value : Number(value);
    }
    return item;
  }

  function parseAria(source) {
    const root = { depth: -1, children: [], props: {} };
    const stack = [root];
    for (const whole of source.split('\n')) {
      const line = whole.trim();
      if (!line || line.startsWith('#')) continue;
      const [, indent, quoted, plain, after = ''] =
        /^(\s*)- (?:('(?:[^']|'')*'|"(?:[^"\\]|\\.)*")(?=:|\s*$)|(\/\w+(?=:)|(?:"(?:[^"\\]|\\.)*"|\/(?:[^/\\]|\\.)+\/|[^:"/])+))(?::\s*(.*))?$/.exec(whole) ?? [];
      if (indent === undefined) throw new Invalid(`cannot read this aria snapshot line: ${line}`);
      while (stack.at(-1).depth >= indent.length) stack.pop();
      const parent = stack.at(-1);
      const item = { depth: indent.length, ...parseAriaKey(quoted ? fromYaml(quoted) : plain.trim(), line) };
      const value = after && fromYaml(after.trim());
      if (item.role.startsWith('/')) parent.props[item.role.slice(1)] = value;
      else if (item.role === 'text') parent.children.push({ text: ariaPattern(value) });
      else {
        if (value) item.children.push({ text: ariaPattern(value) });
        parent.children.push(item);
        stack.push(item);
      }
    }
    return root;
  }

  function ariaContains(received, wanted) {
    const isText = (pattern, text) => textEquals(pattern, {})(text);
    const matches = (item, wanted, isDeep) => {
      if (wanted.text !== undefined) return typeof item === 'string' && isText(wanted.text, item);
      if (item.role !== wanted.role) return false;
      if (wanted.name !== undefined && !isText(wanted.name, item.name)) return false;
      if (Object.entries(wanted.states).some(([state, value]) => (item.states[state] ?? false) !== value)) return false;
      const { children: mode, ...props } = wanted.props;
      if (Object.entries(props).some(([name, value]) => !isText(ariaPattern(value), item.props[name] ?? ''))) return false;
      return fits(item.children, wanted.children, mode, isDeep);
    };
    const fits = (items, wanted, mode, isDeep) => {
      if (isDeep || mode === 'equal' || mode === 'deep-equal') {
        return items.length === wanted.length && items.every((item, at) => matches(item, wanted[at], isDeep || mode === 'deep-equal'));
      }
      let next = 0;
      for (const item of items) if (next < wanted.length && matches(item, wanted[next], false)) next++;
      return next === wanted.length;
    };
    const search = (items) => fits(items, wanted.children, wanted.props.children, false) || items.some((item) => typeof item !== 'string' && search(item.children));
    return search(received);
  }

  // --- explaining a failure ---

  /** What a person would notice about an element, in one line. */
  function outlineOf(element, role) {
    const name = nameOf(element) || (role === 'text' ? normalize(textOf(element)) : '');
    const notes = [];
    if (isDisabled(element)) notes.push('disabled');
    if (['checkbox', 'radio', 'switch'].includes(role) && isChecked(element)) notes.push('checked');
    if (element.getAttribute('aria-expanded')) notes.push(element.getAttribute('aria-expanded') === 'true' ? 'expanded' : 'collapsed');
    if (['INPUT', 'TEXTAREA', 'SELECT'].includes(element.nodeName) && !['checkbox', 'radio', 'submit', 'button', 'reset'].includes(element.type) && element.value) {
      notes.push(`value ${JSON.stringify(element.type === 'password' ? '•••' : element.value.slice(0, 80))}`);
    }
    return `${role}${name ? ` ${JSON.stringify(name.slice(0, 120))}` : ''}${notes.map((note) => ` [${note}]`).join('')}`;
  }

  /** Where an element is, unless it takes no room. Text right in a shadow root has none around it. */
  function areaOf(element) {
    if (!element) return null;
    const { x, y, width, height } = element.getBoundingClientRect();
    return width && height ? [x, y, width, height] : null;
  }

  /** The visible page as indented lines. Stops early on pages too large to describe quickly. */
  function outline() {
    const lines = [];
    const enough = performance.now() + 300;
    const visit = (node, depth) => {
      if (lines.length >= 500 || performance.now() > enough) return;
      if (node.nodeType === Node.TEXT_NODE) {
        const text = normalize(node.data);
        // A field's label is in its name.
        if (text && !node.parentElement?.closest('label')?.control) lines.push({ text: `${'  '.repeat(depth)}text ${JSON.stringify(text.slice(0, 200))}`, element: node.parentElement });
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE || SILENT.has(node.nodeName)) return;
      const style = getComputedStyle(node);
      if (style.display === 'none') return;
      const role = roleOf(node);
      const shown = role && !['presentation', 'document', 'listitem'].includes(role) && style.visibility === 'visible';
      if (shown) lines.push({ text: '  '.repeat(depth) + outlineOf(node, role), element: node });
      if (shown && ['INPUT', 'TEXTAREA', 'SELECT'].includes(node.nodeName)) return;
      const children = [...(node.shadowRoot?.childNodes ?? []), ...node.childNodes];
      // Its name already says what is inside.
      if (shown && NAMED_BY_CONTENT.has(role) && children.every((child) => child.nodeType === Node.TEXT_NODE)) return;
      if (style.visibility !== 'visible' && !node.children.length) return;
      for (const child of children) visit(child, shown ? depth + 1 : depth);
    };
    if (document.body) visit(document.body, 0);
    return lines;
  }

  /** How alike two texts are, from 0 to 1, by the pairs of letters they share. */
  function likeness(one, other) {
    const pairs = (text) => Array.from({ length: Math.max(0, text.length - 1) }, (_, i) => text.slice(i, i + 2));
    const [left, right] = [pairs(one.toLowerCase()), pairs(other.toLowerCase())];
    const total = left.length + right.length;
    let shared = 0;
    for (const pair of left) {
      const at = right.indexOf(pair);
      if (at >= 0) shared += right.splice(at, 1).length;
    }
    return total ? (2 * shared) / total : 0;
  }

  /** Elements that come close to what the first unmatched part of `target` asks for, best first. */
  function similarTo(target) {
    const missing = target.findIndex((_, i) => !query(target.slice(0, i + 1)).length);
    if (missing < 0) return [];
    const part = target[missing];
    const scopes = missing ? query(target.slice(0, missing)) : [document];
    const elements = scopes.flatMap((scope) => [...descendants(scope)]).slice(0, 5000).filter((element) => !SILENT.has(element.nodeName));
    const wanted = (value) => normalize(isRegex(value) ? value.regex.replace(/\\.|[^\w\s]/g, ' ') : String(value ?? '')).slice(0, 200);
    const rank = (candidates, text, least) =>
      candidates
        .map(([element, own, label]) => ({ element, label, score: likeness(text, normalize(own).slice(0, 200)) }))
        .filter(({ score }) => score >= least)
        .sort((a, b) => b.score - a.score);
    const line = (element, extra = '') => `${roleOf(element) ? outlineOf(element, roleOf(element)) : describe(element)}${extra}`;
    const hidden = (element) => (hiddenFromAccessibility(element) ? ' [hidden]' : '');

    let found = [];
    if (part.kind === 'role') {
      const same = elements.filter((element) => roleOf(element) === part.role).map((element) => [element, nameOf(element), line(element, hidden(element))]);
      found = rank(same, wanted(part.name), 0.3);
      if (part.name !== undefined) {
        const others = elements.filter((element) => roleOf(element) && roleOf(element) !== part.role).map((element) => [element, nameOf(element), line(element, hidden(element))]);
        found = [...found, ...rank(others, wanted(part.name), 0.6)].sort((a, b) => b.score - a.score);
      }
    } else if (part.kind === 'text' || part.kind === 'filter') {
      const leaves = elements.filter((element) => !element.children.length && normalize(textOf(element)));
      found = rank(leaves.map((element) => [element, textOf(element), line(element, hidden(element))]), wanted(part.value ?? part.hasText), 0.4);
    } else if (part.kind === 'label') {
      const fields = elements.filter((element) => element.labels?.length || element.hasAttribute('aria-label') || element.hasAttribute('placeholder'));
      found = rank(fields.map((element) => [element, nameOf(element), line(element)]), wanted(part.value), 0.3);
    } else if (part.kind === 'attribute') {
      const having = elements.filter((element) => element.hasAttribute(part.name));
      found = rank(having.map((element) => [element, element.getAttribute(part.name), describe(element)]), wanted(part.value), 0.3);
    } else if (part.kind === 'css') {
      const names = [...part.value.matchAll(/[#.]([\w-]+)/g)].map(([, name]) => name);
      const own = elements.flatMap((element) => [element.id, ...element.classList].filter(Boolean).map((name) => [element, name]));
      found = names.flatMap((name) => rank(own.map(([element, other]) => [element, other, describe(element)]), name, 0.5)).sort((a, b) => b.score - a.score);
    }
    // Next to a good match, poor ones only distract.
    const close = found.filter(({ score }) => score >= found[0].score / 2);
    return [...new Map(close.map((item) => [item.element, item])).values()].slice(0, 3);
  }

  const EVENT_KINDS = [
    [/^(aux|dbl)?click$|^mouse/, MouseEvent], [/^key/, KeyboardEvent], [/^touch/, globalThis.TouchEvent ?? Event], [/^pointer|pointercapture$/, PointerEvent],
    [/^(focus|blur)/, FocusEvent], [/^drag|^drop$/, DragEvent], [/^wheel$/, WheelEvent], [/^(before)?input$/, InputEvent],
  ];

  // --- entry points ---

  const FUNCTIONS = {
    aim: async (wanted, timeout) => {
      // What the test ran itself may begin to move something with the next picture.
      if (wanted.after_script) change();
      const end = performance.now() + timeout;
      let attempts = 0;
      let isFirstLook = true;
      const attempt = () => {
        attempts++;
        const aimed = aimAt(wanted, isFirstLook);
        if (typeof aimed === 'string') return aimed;
        press = wanted.press ? { element: aimed.element, landed: undefined } : null;
        return { value: { ...aimed.point, on_canvas: hitTest(aimed.point) instanceof HTMLCanvasElement } };
      };
      const found = await until(attempt, timeout);
      if (!('ok' in found)) return found;
      // Many apps only listen to what they show once it is drawn.
      const waits = [...(found.waits ?? [])];
      if (attempts > 1 || isTreeFresh) {
        waits.push(['notice', 'drawing', performance.now()]);
        await new Promise(whenDrawn);
      }
      isFirstLook = false;
      const again = await until(attempt, Math.max(end - performance.now(), 0));
      return { ...again, waits: [...waits, ...(again.waits ?? [])] };
    },

    /** Notes whether the next mouse move starts a drag and drop that the page allows. */
    watch_drag: () => {
      let started = null;
      const onDrag = (event) => (started = event);
      const onMove = () => {
        addEventListener('dragstart', onDrag, { capture: true, once: true });
        // The drag starts in the same turn as the move.
        outcome = new Promise((resolve) => setTimeout(() => resolve(Boolean(started) && !started.defaultPrevented)));
      };
      let outcome = Promise.resolve(false);
      addEventListener('mousemove', onMove, { capture: true, once: true });
      dragging = async () => {
        const result = await outcome;
        removeEventListener('mousemove', onMove, true);
        removeEventListener('dragstart', onDrag, true);
        return result;
      };
      return { ok: null };
    },
    drag_started: async () => ({ ok: (await dragging?.()) ?? false }),

    /** Leaves what `target` finds in `__everytest.found` and answers how many that are. */
    find: ({ target, all, control }, timeout) => {
      if (all) return { ok: (__everytest.found = query(target)).length };
      return onceDrawn(target, () => {
        const element = one(target);
        if (!element) return 'no element matches';
        __everytest.found = [control ? controlOf(element) : element];
        return { value: 1 };
      }, timeout);
    },

    scroll_into_view: (target, timeout) =>
      until(() => {
        const element = one(target);
        if (!element) return 'no element matches';
        if (!isVisible(element)) return `${describe(element)} is not visible`;
        if (isMoving(element) || !stoodStill(element)) return `${describe(element)} is still moving`;
        holderOf(drawnOf(element), element).scrollIntoViewIfNeeded(true);
        return { value: null };
      }, timeout),

    /** Holds still what would differ from one picture to the next, until `after_picture`. */
    before_picture: async ({ settle, style, hidesCaret, stopsAnimations }) => {
      if (settle !== null) {
        for (let frame = 0; frame < 2; frame++) await new Promise(whenDrawn);
        if (settle) await new Promise((done) => setTimeout(done, settle));
      }
      restore();
      const roots = (root) => [root, ...[...root.querySelectorAll('*')].flatMap((e) => (e.shadowRoot ? roots(e.shadowRoot) : []))];
      for (const root of roots(document)) {
        if (style) {
          const added = Object.assign(document.createElement('style'), { textContent: style });
          (root === document ? document.documentElement : root).append(added);
          restored.push(() => added.remove());
        }
        if (hidesCaret) {
          for (const { style } of root.querySelectorAll('input, textarea, [contenteditable]')) {
            const before = [style.getPropertyValue('caret-color'), style.getPropertyPriority('caret-color')];
            style.setProperty('caret-color', 'transparent', 'important');
            restored.push(() => style.setProperty('caret-color', ...before));
          }
        }
        if (stopsAnimations) stopAnimations(root);
      }
      await document.fonts.ready;
      return { ok: null };
    },
    after_picture: () => {
      restore();
      return { ok: null };
    },
    mask: ({ target, color }) => {
      const cover = document.createElement('div');
      cover.style.cssText = 'all: initial; position: fixed; inset: 0; z-index: 2147483647; pointer-events: none; overflow: hidden';
      for (const element of query(target)) {
        const { x, y, width, height } = element.getBoundingClientRect();
        const box = document.createElement('div');
        box.style.cssText = `all: initial; position: absolute; left: ${x}px; top: ${y}px; width: ${width}px; height: ${height}px; background-color: ${color}`;
        cover.append(box);
      }
      document.documentElement.append(cover);
      restored.push(() => cover.remove());
      return { ok: null };
    },
    picture_place: (target, timeout) =>
      until(() => {
        const element = one(target);
        if (!element) return 'no element matches';
        if (!isVisible(element)) return `${describe(element)} is not visible`;
        if (isMoving(element) || !stoodStill(element)) return `${describe(element)} is still moving`;
        element.scrollIntoViewIfNeeded(true);
        const { x, y, width, height } = element.getBoundingClientRect();
        return { value: { x, y, width, height } };
      }, timeout),
    extent: () => {
      const { documentElement: root, body } = document;
      const longest = (name) => Math.max(...['scroll', 'offset', 'client'].flatMap((kind) => [root[kind + name], body?.[kind + name] ?? 0]));
      const { pageLeft, pageTop, scale } = visualViewport;
      return {
        ok: { seen: { x: pageLeft, y: pageTop }, scale, window: [innerWidth, innerHeight], page: [longest('Width'), longest('Height')] },
      };
    },

    select_text: (target, timeout) =>
      onceDrawn(target, () => {
        const found = one(target);
        if (!found) return 'no element matches';
        const element = controlOf(found);
        if (!isVisible(element)) return `${describe(element)} is not visible`;
        if (['INPUT', 'TEXTAREA'].includes(element.nodeName)) element.select();
        else getSelection().selectAllChildren(element);
        element.focus();
        return { value: null };
      }, timeout, true),

    dispatch_event: ({ target, type, init }, timeout) =>
      onceDrawn(target, () => {
        const element = one(target);
        if (!element) return 'no element matches';
        const Kind = EVENT_KINDS.find(([names]) => names.test(type))?.[1] ?? Event;
        element.dispatchEvent(new Kind(type, { bubbles: true, cancelable: true, composed: true, ...init }));
        return { value: null };
      }, timeout),

    // A new document has no press to report on: the click landed and navigated.
    landed: ({ inFrame }) => {
      // A press that never arrived went to what is around the frame.
      const landed = press ? press.landed ?? (!inFrame || isTicked) : true;
      press = null;
      return { ok: landed };
    },

    prepare_fill: ({ target, text }, timeout) =>
      onceDrawn(target, () => {
        const found = one(target);
        if (!found) return 'no element matches';
        const element = controlOf(found);
        if (!isVisible(element)) return `${describe(element)} is not visible`;
        if (!isEditable(element)) return `${describe(element)} is not editable`;
        element.focus();
        if (element instanceof HTMLInputElement && !['text', 'email', 'password', 'search', 'tel', 'url', 'number'].includes(element.type)) {
          if (['checkbox', 'radio', 'file', 'button', 'submit', 'image', 'reset'].includes(element.type)) throw new Invalid(`cannot fill an input of type "${element.type}"`);
          element.value = text;
          if (element.value !== text) throw new Invalid(`"${text}" is not a valid ${element.type}`);
          element.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
          element.dispatchEvent(new Event('change', { bubbles: true }));
          return { value: [false, false] };
        }
        if (element.select) element.select();
        else if (element.isContentEditable) getSelection().selectAllChildren(element);
        else throw new Invalid(`${describe(element)} is not an input, textarea or editable element`);
        return { value: [true, element.type === 'password'] };
      }, timeout, true),

    /** Whether that field is for a password; `null` if there is no field yet. */
    hides_text: (target) => {
      const found = query(target);
      const element = found.length === 1 ? controlOf(found[0]) : null;
      const isField = element?.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(element?.nodeName);
      return { ok: isField ? element.type === 'password' : null };
    },

    /** Whether typing goes where a password goes; `null` if that is up to a frame. */
    types_secret: () => {
      let element = document.activeElement;
      while (element?.shadowRoot?.activeElement) element = element.shadowRoot.activeElement;
      return { ok: ['IFRAME', 'FRAME'].includes(element?.nodeName) ? null : element?.type === 'password' };
    },

    /** Answers whether the page has yet to hear where the caret is, in a text it takes care of itself. */
    focus: (target, timeout) =>
      onceDrawn(target, () => {
        const element = one(target);
        if (!element) return 'no element matches';
        element.focus();
        return { value: element.isContentEditable && isFocusFresh };
      }, timeout),

    blur: (target, timeout) =>
      until(() => {
        const element = one(target);
        if (!element) return 'no element matches';
        element.blur();
        return { value: null };
      }, timeout),

    select: ({ target, options }, timeout) =>
      onceDrawn(target, () => {
        const found = one(target);
        if (!found) return 'no element matches';
        const element = controlOf(found);
        if (element.nodeName !== 'SELECT') throw new Invalid(`${describe(element)} is not a <select>`);
        if (isDisabled(element)) return `${describe(element)} is disabled`;
        const chosen = options.map((wanted) =>
          [...element.options].find((option, index) =>
            typeof wanted === 'string'
              ? option.value === wanted || normalize(option.label) === normalize(wanted)
              : (wanted.value === undefined || option.value === wanted.value) &&
                (wanted.label === undefined || normalize(option.label) === normalize(wanted.label)) &&
                (wanted.index === undefined || index === wanted.index),
          ),
        );
        if (chosen.includes(undefined)) return 'the option does not exist yet';
        for (const option of element.options) option.selected = chosen.includes(option);
        element.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
        element.dispatchEvent(new Event('change', { bubbles: true }));
        return { value: chosen.map((option) => option.value) };
      }, timeout),

    idle: () => new Promise((done) => requestIdleCallback(() => done({ ok: null }))),
    drawn: () => new Promise((done) => whenDrawn(() => done({ ok: null }))),

    /** Text has another size until its font is there, and only drawing it makes a page ask for that font. */
    fonts_loaded: async ({ isFresh }) => {
      if (isFresh) await new Promise(whenDrawn);
      if (document.fonts.status === 'loading' && !areFontsSlow) {
        areFontsSlow = await Promise.race([
          document.fonts.ready.then(() => false),
          new Promise((resolve) => setTimeout(resolve, 400, true)),
        ]);
      }
      return { ok: null };
    },

    wait_for: ({ target, state: wanted }, timeout) =>
      until(() => {
        const found = query(target);
        const visible = found.some(isVisible);
        const reached = { attached: found.length > 0, detached: !found.length, visible, hidden: !visible }[wanted];
        return reached ? { value: null } : `waiting for it to be ${wanted}; ${found.length} elements match`;
      }, timeout, true),

    expect: ({ target, matcher, not, ...check }, timeout) =>
      until(() => {
        const run = target ? CHECKS[matcher] : PAGE_CHECKS[matcher];
        if (!run) throw new Invalid(`unknown expectation "${matcher}"`);
        const { pass, received, missing } = target ? run(query(target), check) : run(check);
        const holds = not ? !pass && (!missing || ['toBeVisible', 'toBeAttached', 'toBeInViewport'].includes(matcher)) : pass;
        const is_secret = ['toHaveValue', 'toBeEmpty'].includes(matcher) && query(target).some((e) => controlOf(e).type === 'password');
        return holds ? { value: { is_secret } } : JSON.stringify({ received, is_secret });
      }, timeout, true),

    /** Reads now for `count` and `state`; other properties wait for the element. */
    read: ({ target, property, name, ...options }, timeout) => {
      const READ = {
        aria: (e) => lookAt(e, options), text: (e) => e.textContent, inner_text: (e) => e.innerText, html: (e) => e.innerHTML, value: (e) => controlOf(e).value,
        attribute: (e) => e.getAttribute(name), checked: (e) => isChecked(controlOf(e)), disabled: (e) => isDisabled(controlOf(e)), enabled: (e) => !isDisabled(controlOf(e)), editable: (e) => isEditable(controlOf(e)),
        box: (e) => {
          const { x, y, width, height } = e.getBoundingClientRect();
          return width || height ? { x, y, width, height } : null;
        },
      };
      if (property === 'count') return { ok: query(target).length };
      if (property === 'all_text') return { ok: query(target).map((e) => e.textContent) };
      if (property === 'all_inner_text') return { ok: query(target).map((e) => e.innerText) };
      if (property === 'visible' || property === 'hidden') {
        const element = one(target);
        return { ok: (element !== null && isVisible(element)) === (property === 'visible') };
      }
      return onceDrawn(target, () => {
        const element = one(target);
        return element ? { value: READ[property](element) } : 'no element matches';
      }, timeout);
    },

    leave: () => {
      for (const frame of document.querySelectorAll('iframe, frame, object, embed')) frame.remove();
      leaving = true;
      window.name = '';
      return { ok: null };
    },
    /** The page as it is, and what comes close when nothing matches `target`. */
    look: ({ target }) => {
      const similar = target ? similarTo(target) : [];
      const lines = outline();
      const centre = similar[0]?.element ?? (target && query(target)[0]);
      const focus = centre ? lines.findIndex(({ element }) => element && (element === centre || centre.contains(element) || element.contains(centre) && !element.children.length)) : -1;
      const wanted = target && query(target)[0];
      const missing = Boolean(target && !wanted);
      return {
        ok: { url: location.href, title: document.title, missing, covered: wanted ? coverOf(wanted) : null, similar: similar.map(({ label }) => label), outline: lines.map(({ text }) => text), focus: focus < 0 ? null : focus, areas: lines.map(({ element }) => areaOf(element)), similar_areas: similar.map(({ element }) => areaOf(element)), size: [innerWidth, innerHeight] },
      };
    },
    title: () => ({ ok: document.title }),
    rest: (_, timeout) => rest(timeout),
    content: () => ({ ok: (document.doctype ? `<!DOCTYPE ${document.doctype.name}>` : '') + document.documentElement.outerHTML }),
  };

  // Registered before any script of the page, so it can keep them from storing something while the tab is reset.
  let leaving = false;
  const endings = ['beforeunload', 'pagehide', 'visibilitychange'];
  // Where a page may not listen to it, the browser reports trying as an error.
  if (document.featurePolicy?.allowsFeature('unload') ?? true) endings.push('unload');
  for (const type of endings) {
    addEventListener(type, (event) => leaving && event.stopImmediatePropagation(), true);
  }

  globalThis.__everytest = {
    tick,
    introduce,
    outwards,
    query: (target) => (target ? query(target) : []),
    run: async (name, argument, timeout) => {
      try {
        const { waits, ...outcome } = await FUNCTIONS[name](argument, timeout);
        if (!waits?.length) return outcome;
        const now = performance.now();
        return { waited: [waits.map(([kind, detail, since]) => [kind, detail, now - since]), outcome] };
      } catch (error) {
        if (error instanceof Invalid) return { invalid: error.message };
        throw error;
      }
    },
  };
})();
