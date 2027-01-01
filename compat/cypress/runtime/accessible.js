// Finding elements as assistive technology knows them: by role and name, by their own text, by their label.

const tokensOf = (element) => (element.getAttribute('role') ?? '').split(/\s+/).filter(Boolean);
const ROLES = new Set(
  `alert alertdialog application article banner blockquote button caption cell checkbox code columnheader combobox complementary contentinfo definition
  deletion dialog directory document emphasis feed figure form generic grid gridcell group heading img insertion link list listbox listitem log main mark
  marquee math menu menubar menuitem menuitemcheckbox menuitemradio meter navigation none note option paragraph presentation progressbar radio radiogroup
  region row rowgroup rowheader scrollbar search searchbox separator slider spinbutton status strong subscript superscript switch tab table tablist tabpanel
  term textbox time timer toolbar tooltip tree treegrid treeitem
  doc-abstract doc-acknowledgments doc-afterword doc-appendix doc-backlink doc-biblioentry doc-bibliography doc-biblioref doc-chapter doc-colophon
  doc-conclusion doc-cover doc-credit doc-credits doc-dedication doc-endnote doc-endnotes doc-epigraph doc-epilogue doc-errata doc-example doc-footnote
  doc-foreword doc-glossary doc-glossref doc-index doc-introduction doc-noteref doc-notice doc-pagebreak doc-pagefooter doc-pageheader doc-pagelist doc-part
  doc-preface doc-prologue doc-pullquote doc-qna doc-subtitle doc-tip doc-toc graphics-document graphics-object graphics-symbol`.split(/\s+/),
);

const isLabelledAs = (element) => Boolean(element.getAttribute('aria-label') || element.getAttribute('aria-labelledby'));
const TEXT_TYPES = { email: 'textbox', tel: 'textbox', text: 'textbox', url: 'textbox', search: 'searchbox' };
const INPUT_TYPES = { button: 'button', image: 'button', reset: 'button', submit: 'button', checkbox: 'checkbox', radio: 'radio', range: 'slider', number: 'spinbutton' };
const SCOPES = { row: 'rowheader', rowgroup: 'rowheader' };
/** The role that an element has by what it is: its name, or what its attributes make of it. */
const NATIVE_ROLES = {
  ...Object.fromEntries(['article', 'blockquote', 'button', 'caption', 'code', 'dialog', 'figure', 'main', 'mark', 'math', 'meter', 'option', 'strong', 'table', 'time'].map((name) => [name, name])),
  ...Object.fromEntries(['b', 'bdo', 'data', 'div', 'hgroup', 'i', 'pre', 'q', 'samp', 'small', 'span', 'u'].map((name) => [name, 'generic'])),
  ...Object.fromEntries(['h1', 'h2', 'h3', 'h4', 'h5', 'h6'].map((name) => [name, 'heading'])),
  ...Object.fromEntries(['address', 'details', 'fieldset', 'optgroup'].map((name) => [name, 'group'])),
  ...{ header: 'banner', footer: 'contentinfo', aside: 'complementary', nav: 'navigation', ul: 'list', ol: 'list', menu: 'list', li: 'listitem', datalist: 'listbox' },
  ...{ dd: 'definition', dt: 'term', dfn: 'term', del: 'deletion', ins: 'insertion', em: 'emphasis', sub: 'subscript', sup: 'superscript', p: 'paragraph', hr: 'separator' },
  ...{ output: 'status', progress: 'progressbar', textarea: 'textbox', tr: 'row', thead: 'rowgroup', tbody: 'rowgroup', tfoot: 'rowgroup' },
  a: (element) => (element.getAttribute('href') ? 'link' : 'generic'),
  area: (element) => (element.getAttribute('href') ? 'link' : 'generic'),
  form: (element) => (isLabelledAs(element) || element.getAttribute('name') ? 'form' : null),
  img: (element) => (element.getAttribute('alt') === '' ? 'presentation' : 'img'),
  input: (element) => (TEXT_TYPES[element.type] ? (element.hasAttribute('list') ? 'combobox' : TEXT_TYPES[element.type]) : (INPUT_TYPES[element.type] ?? null)),
  section: (element) => (isLabelledAs(element) ? 'region' : 'generic'),
  select: (element) => (element.multiple || element.size > 1 ? 'listbox' : 'combobox'),
  td: (element) => ({ table: 'cell', grid: 'gridcell', treegrid: 'gridcell' })[element.closest('table')?.getAttribute('role') ?? 'table'],
  th: (element) => SCOPES[element.getAttribute('scope')] ?? 'columnheader',
};
/** The elements that HTML has for a role, as an error names them. */
const NATIVE_ELEMENTS = {
  ...Object.fromEntries(['article', 'blockquote', 'caption', 'code', 'dialog', 'figure', 'form', 'main', 'mark', 'math', 'meter', 'option', 'strong', 'table', 'time'].map((name) => [name, [name]])),
  ...Object.fromEntries(['checkbox', 'radio', 'searchbox', 'slider', 'spinbutton'].map((role) => [role, ['input']])),
  ...{ banner: ['header'], button: ['input', 'button'], cell: ['td'], columnheader: ['th'], combobox: ['input', 'select'], complementary: ['aside'], contentinfo: ['footer'] },
  ...{ definition: ['dd'], deletion: ['del'], document: ['html'], emphasis: ['em'], gridcell: ['td'], group: ['details', 'fieldset', 'optgroup', 'address'], heading: ['h1', 'h2', 'h3', 'h4', 'h5', 'h6'] },
  ...{ img: ['img'], insertion: ['ins'], link: ['a', 'area'], list: ['menu', 'ol', 'ul'], listbox: ['select', 'datalist'], listitem: ['li'], navigation: ['nav'], paragraph: ['p'] },
  ...{ presentation: ['img'], progressbar: ['progress'], region: ['section'], row: ['tr'], rowgroup: ['tbody', 'tfoot', 'thead'], rowheader: ['th'], separator: ['hr'], status: ['output'] },
  ...{ subscript: ['sub'], superscript: ['sup'], term: ['dfn', 'dt'], textbox: ['input', 'textarea'] },
  generic: ['a', 'area', 'aside', 'b', 'bdo', 'body', 'data', 'div', 'footer', 'header', 'hgroup', 'i', 'pre', 'q', 'samp', 'section', 'small', 'span', 'u'],
};

const nativeRoleOf = (element) => {
  const role = NATIVE_ROLES[nameOf(element)];
  return (typeof role === 'function' ? role(element) : role) ?? null;
};
const roleOf = (element) => {
  const said = tokensOf(element).find((token) => ROLES.has(token));
  const native = nativeRoleOf(element);
  return { role: said ?? native, isNative: !said || said === native };
};

/** Whether assistive technology is not told of an element. */
const isKeptFromTree = (element) => {
  if (styleOf(element).visibility === 'hidden') return true;
  for (let above = element; above; above = above.parentElement) {
    if (above.getAttribute('aria-hidden') === 'true' || styleOf(above).display === 'none') return true;
  }
  return false;
};

// --- names ---

const NAMED_BY_CONTENT = new Set([
  'button', 'cell', 'checkbox', 'columnheader', 'gridcell', 'heading', 'label', 'legend', 'link', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'option', 'radio', 'row',
  'rowheader', 'switch', 'tab', 'tooltip', 'treeitem',
]);
/** Roles that take no name, if an attribute gives them. */
const NAMELESS = new Set(['caption', 'code', 'deletion', 'emphasis', 'generic', 'insertion', 'paragraph', 'strong', 'subscript', 'superscript']);
const isLeftOut = (element) => element.getAttribute('aria-hidden') === 'true' || styleOf(element).display === 'none' || styleOf(element).visibility === 'hidden';
const referred = (element, attribute) =>
  (element.getAttribute(attribute) ?? '').split(/\s+/).filter(Boolean).map((id) => element.getRootNode().getElementById?.(id)).filter(Boolean);
const childOf = (element, name) => [...element.children].find((child) => nameOf(child) === name);

/** The name of an element, as the W3C's "Accessible Name and Description Computation" puts it together. */
const accessibleName = (root) => {
  const seen = new Set();
  const contentOf = (element, how) => {
    const parts = [...(element.assignedNodes?.() ?? []), ...(element.shadowRoot ?? element).childNodes, ...referred(element, 'aria-owns')].map((child) => {
      const text = partOf(child, { ...how, isNested: true, isReferred: false });
      return isElement(child) && styleOf(child).display !== 'inline' ? ` ${text} ` : text;
    });
    return parts.join('');
  };
  const chosenIn = (element) => (nameOf(element) === 'select' ? [...element.selectedOptions] : [...element.querySelectorAll('[role="option"]')].filter((one) => one.getAttribute('aria-selected') === 'true'));
  /** What a field inside a name has in it. */
  const valueOf = (element, role, how) => {
    if (role === 'combobox' || role === 'listbox') {
      const chosen = chosenIn(element);
      if (chosen.length || !('value' in element)) return chosen.map((one) => partOf(one, { ...how, isNested: true })).join(' ');
      return element.value;
    }
    if (['meter', 'progressbar', 'scrollbar', 'slider', 'spinbutton'].includes(role)) return element.getAttribute('aria-valuetext') ?? element.getAttribute('aria-valuenow') ?? element.getAttribute('value') ?? '';
    if (role === 'textbox' || role === 'searchbox') return 'value' in element ? element.value : element.textContent;
    return null;
  };
  const ofHost = (element, how) => {
    const name = nameOf(element);
    const captions = { fieldset: 'legend', table: 'caption' };
    if (captions[name]) {
      const caption = childOf(element, captions[name]);
      return caption ? partOf(caption, { ...how, isNested: true, isReferred: true }) : null;
    }
    if (name === 'svg') {
      const title = childOf(element, 'title');
      return title ? title.textContent : null;
    }
    if (name === 'img' || name === 'area') return element.getAttribute('alt') || null;
    if (name === 'optgroup') return element.getAttribute('label');
    if (name === 'input') {
      if (['button', 'submit', 'reset'].includes(element.type)) return element.value || { submit: 'Submit', reset: 'Reset' }[element.type] || null;
      if (element.type === 'image' && !element.labels?.length) return element.getAttribute('alt') || element.title || 'Submit Query';
    }
    if (!element.labels?.length) return null;
    seen.add(element);
    const labels = [...element.labels].map((label) => partOf(label, { ...how, isNested: true, isReferred: false })).filter(Boolean);
    return labels.length ? labels.join(' ') : null;
  };
  const partOf = (node, how) => {
    if (seen.has(node)) return '';
    if (!isElement(node)) return node.nodeType === 3 ? node.textContent : '';
    const { isNested = false, isReferred = false, isShown = true, isInReference = false } = how;
    if (isNested && !isReferred && isShown && isLeftOut(node)) return '';
    const { role } = roleOf(node);
    const labels = isInReference ? [] : referred(node, 'aria-labelledby');
    if (labels.length) return labels.map((label) => partOf(label, { isNested: true, isReferred: true, isInReference: true, isShown: !isLeftOut(label) })).join(' ');
    const value = isNested ? valueOf(node, role, how) : null;
    const label = (node.getAttribute('aria-label') ?? '').trim();
    if (label && (value === null || isReferred)) {
      if (!isReferred) seen.add(node);
      return label;
    }
    const said = value ?? (role === 'menu' ? '' : ['none', 'presentation'].includes(role) ? null : ofHost(node, how));
    if (said !== null) {
      seen.add(node);
      return said;
    }
    if (isNested || NAMED_BY_CONTENT.has(role)) {
      seen.add(node);
      const text = contentOf(node, how);
      if (text.trim()) return text;
    }
    return isNested && !isReferred ? '' : (node.getAttribute('title') ?? '');
  };
  const { role, isNative } = roleOf(root);
  return !isNative && NAMELESS.has(role) ? '' : partOf(root, {}).trim().replace(/\s\s+/g, ' ');
};

// --- what was asked for ---

const isMatcher = (value) => ['string', 'function'].includes(typeof value) || (typeof value === 'number' && !Number.isNaN(value)) || isRegExp(value);
/** Whether a text is the one that is wanted. */
const matcher = (wanted, isExact = true) => {
  if (typeof wanted === 'function') return wanted;
  if (isRegExp(wanted)) {
    return (text) => {
      wanted.lastIndex = 0;
      const fits = wanted.test(text);
      wanted.lastIndex = 0;
      return fits;
    };
  }
  const words = String(wanted);
  return isExact ? (text) => text === words : (text) => text.toLowerCase().includes(words.toLowerCase());
};

const ACCEPTED = {
  getByRole: ['name', 'hidden', 'native', 'timeout', 'log', 'includeShadowDom'],
  getByText: ['exact', 'timeout', 'log', 'includeShadowDom'],
  getByLabelText: ['exact', 'timeout', 'log', 'includeShadowDom'],
};
const FILTERS = {
  level: "`.filter('h2, [aria-level=2]')`",
  checked: "`.filter(':checked')` for a native checkbox or radio, or `.filter('[aria-checked=true]')` for an element with a `role` attribute",
  selected: "`.filter(':selected')` or `.filter('[aria-selected=true]')`",
  pressed: "`.filter('[aria-pressed=true]')`",
  expanded: "`.filter('[aria-expanded=true]')`",
  current: "`.filter('[aria-current=page]')`",
  busy: "`.filter('[aria-busy=true]')`",
  value: "`.filter('[aria-valuenow=50]')`",
};
const INSTEAD = {
  getByText: { ignore: '`.not()` with that selector', normalizer: 'a regular expression as the text, such as `/^order placed$/i`' },
  getByLabelText: { normalizer: 'a regular expression as the label text, such as `/^full name$/i`' },
};
/** What to do in place of an option of Testing Library. */
const adviceFor = (name, option) => {
  if (name === 'getByRole') return Object.hasOwn(FILTERS, option) ? ` To narrow the results by \`${option}\`, chain ${FILTERS[option]} instead.` : '';
  const instead = { selector: '`.filter()` with that selector', container: `chaining off that element, as in \`cy.get(selector).${name}(text)\`, or \`.within()\``, ...INSTEAD[name] };
  return Object.hasOwn(instead, option) ? ` Instead of \`${option}\`, use ${instead[option]}.` : '';
};
const passed = (value) => `You passed: \`${Array.isArray(value) ? `[${value.join(', ')}]` : describeSubject(value)}\``;
const checkAccepted = (name, options) => {
  const refuse = (what) => stop(`\`cy.${name}()\` ${what}`);
  if (options === null || typeof options !== 'object' || isRegExp(options) || Array.isArray(options)) refuse(`only accepts an options object as its second argument. ${passed(options)}`);
  const other = Object.keys(options).find((option) => !ACCEPTED[name].includes(option));
  if (other) refuse(`does not accept the \`${other}\` option.${adviceFor(name, other)} It accepts: ${ACCEPTED[name].map((option) => `\`${option}\``).join(', ')}.`);
  if (options.name !== undefined && !isMatcher(options.name)) refuse(`only accepts a string, number, regular expression, or function for its \`name\` option. ${passed(options.name)}`);
  for (const option of ACCEPTED[name]) {
    const kind = option === 'timeout' ? 'number' : 'boolean';
    if (option !== 'name' && options[option] !== undefined && typeof options[option] !== kind) refuse(`only accepts a \`${kind}\` for its \`${option}\` option. ${passed(options[option])}`);
  }
};

/** All elements below a root, in the order of the page: those of a shadow come where it is. */
const below = (root, intoShadows) => {
  if (!intoShadows) return [...root.querySelectorAll('*')];
  const all = [];
  const visit = (node) => {
    for (const child of node.children) {
      all.push(child);
      visitAll(child);
    }
  };
  const visitAll = (node) => {
    if (node.shadowRoot) visit(node.shadowRoot);
    visit(node);
  };
  visitAll(root);
  return all;
};
const inOrder = (one, other) => (one.compareDocumentPosition(other) & 4 ? -1 : 1);

/** What all three have in common: where they look, and what they say if that was in vain. */
const queryBy = (name, prepare) => {
  query(
    name,
    function (wanted, options = {}) {
      const { isWanted, what, more = () => '' } = prepare(wanted, options);
      this.set('timeout', options.timeout ?? this.extra.timeout);
      const shadows = goesIntoShadows(options);
      let from;
      let isWhole;
      let all = [];
      const placed = () => (!isWhole && isElement(from[0]) ? `${what} within the element: ${describeElements(from)}` : what);
      this.set('onFail', (error) => {
        if (/never found it|^Not enough elements found\. Found '0'/.test(error.message) && from) error.message = `Expected to find ${placed()}, but never did.${more(all)}`;
        else if (/not to exist in the DOM/.test(error.message)) error.message = `Expected not to find ${placed()}, but continuously found it.`;
        return error;
      });
      return (subject) => {
        if (!this.isFirst) {
          checkSubject({ name, before: this.before, definition: { subject: ['element', 'window', 'document'] } }, subject);
          checkAttached(this, subject);
        }
        const start = this.isFirst ? base() : isJQuery(subject) ? subject : $(subject);
        isWhole = isWindow(start[0]) || isDocument(start[0]);
        from = isWindow(start[0]) ? $(start[0].document.body) : isDocument(start[0]) ? $(start[0].body) : start;
        all = [...new Set(from.toArray().flatMap((root) => below(root, shadows)))];
        if (from.length > 1 && !shadows) all.sort(inOrder);
        return marked($(all.filter(isWanted)), String(wanted));
      };
    },
    { subject: 'optional' },
  );
};
const wantedAs = (wanted) => (typeof wanted === 'function' ? `a function${wanted.name ? ` (${wanted.name})` : ''}` : isRegExp(wanted) ? String(wanted) : `"${wanted}"`);

const namesShown = (names) => `${names.slice(0, 5).map((name) => (name ? `"${name}"` : '(no name)')).join(', ')}${names.length > 5 ? ` and ${names.length - 5} more` : ''}`;
/** The roles that a page has, for the one who asked for another. */
const rolesIn = (elements, isAnyShown) => {
  const found = new Map();
  for (const element of elements) {
    const { role } = roleOf(element);
    if (!role || role === 'generic' || (!isAnyShown && isKeptFromTree(element))) continue;
    found.set(role, [...(found.get(role) ?? []), accessibleName(element)]);
  }
  const accessible = isAnyShown ? '' : 'accessible ';
  if (!found.size) return `\n\nNo ${accessible}elements with a role were found${isAnyShown ? '.' : ', but some elements may be hidden from the accessibility tree. To include them, pass `{ hidden: true }`.'}`;
  const lines = [...found].slice(0, 20).map(([role, names]) => `  - ${role}: ${namesShown(names)}`);
  if (found.size > 20) lines.push(`  - and ${found.size - 20} more roles`);
  return `\n\nHere are the ${accessible}roles that were found, with the accessible name of each element:\n\n${lines.join('\n')}`;
};

const [ownMajor, ownMinor = Infinity] = String(window.__everytest_given.version).split('.').map(Number);
const isSince = (major, minor) => ownMajor > major || (ownMajor === major && ownMinor >= minor);

if (isSince(16, 2)) {
  queryBy('getByRole', (wanted, options) => {
    if (typeof wanted !== 'string' || !wanted) stop(`\`cy.getByRole()\` requires a role as its first argument, such as \`'button'\` or \`'heading'\`. ${passed(wanted)}`);
    checkAccepted('getByRole', options);
    const { name, hidden = false, native } = options;
    const elements = NATIVE_ELEMENTS[wanted];
    if (native && !elements) stop(`\`cy.getByRole()\` was passed \`native: true\`, but HTML has no native element with the role \`${wanted}\`, so only a \`role\` attribute can give an element that role. Remove \`native: true\` to find it.`);
    const isNativeOnly = Boolean(elements) && native !== false;
    const fits = name === undefined ? null : matcher(name);
    const isOne = (element, takesAny) => {
      const { role, isNative } = roleOf(element);
      return role === wanted && (takesAny || isNative) && (hidden || !isKeptFromTree(element)) && (!fits || fits(accessibleName(element), element));
    };
    return {
      isWanted: (element) => isOne(element, !isNativeOnly),
      what: `an ${hidden ? '' : 'accessible '}${isNativeOnly ? 'native ' : ''}element with the role "${wanted}"${fits ? ` and name ${wantedAs(name)}` : ''}`.replace(/^an native/, 'a native'),
      more: (all) => {
        const isSkipped = isNativeOnly && all.some((element) => isOne(element, true));
        const skipped = `\n\nSome elements have the role "${wanted}" only through a \`role\` attribute, so they were skipped. The native elements for this role are: ${elements?.map((one) => `\`<${one}>\``).join(', ')}. To include elements with a \`role\` attribute, pass \`{ native: false }\`.`;
        return `${isSkipped ? skipped : ''}${rolesIn(all, hidden)}`;
      },
    };
  });
}

const BUTTONS = ['button', 'submit', 'reset'];
const ownTextOf = (element) => tidy(nameOf(element) === 'input' ? (BUTTONS.includes(element.type) ? element.value : '') : [...element.childNodes].filter(({ nodeType }) => nodeType === 3).map(({ data }) => data).join(''));

const CONTROLS = 'button, input, meter, output, progress, select, textarea';
const labelTextOf = (label) => {
  const copy = label.cloneNode(true);
  copy.querySelectorAll(CONTROLS).forEach((control) => control.remove());
  return tidy(copy.textContent);
};
/** All that an element can be called by a label: its own word, then what it refers to or is labelled with, together and one by one. */
const labelsOf = (element) => {
  const referredTo = referred(element, 'aria-labelledby').map((one) => tidy(one.textContent));
  const texts = referredTo.length ? referredTo : [...(element.labels ?? [])].map(labelTextOf).filter(Boolean);
  const own = element.getAttribute('aria-label');
  return [...(own === null ? [] : [tidy(own)]), ...(texts.length ? [tidy(texts.join(' '))] : []), ...(texts.length > 1 ? texts : [])];
};

if (isSince(16, 7)) {
  const prepare = (name, about, describe, isThis) => (wanted, options) => {
    if (!isMatcher(wanted) || wanted === '') stop(`\`cy.${name}()\` requires the ${about} to find as its first argument: a string, number, regular expression, or function. ${passed(wanted)}`);
    checkAccepted(name, options);
    const fits = matcher(wanted, options.exact);
    const isPattern = typeof wanted === 'function' || isRegExp(wanted);
    return { isWanted: (element) => isThis(element, fits), what: `an element ${describe(isPattern ? 'matching' : options.exact === false ? 'part' : 'whole', wantedAs(wanted))}` };
  };
  queryBy('getByText', prepare('getByText', 'text', (how, text) => ({ matching: `with text matching ${text}`, part: `whose text contains ${text}`, whole: `with the text ${text}` })[how], (element, fits) => !['script', 'style'].includes(nameOf(element)) && fits(ownTextOf(element), element)));
  queryBy('getByLabelText', prepare('getByLabelText', 'label text', (how, text) => ({ matching: `with a label matching ${text}`, part: `with a label containing ${text}`, whole: `with the label ${text}` })[how], (element, fits) => labelsOf(element).some((text) => fits(text, element))));
}
