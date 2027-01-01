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

const isLabelledAs = (element) => element.hasAttribute('aria-label') || element.hasAttribute('aria-labelledby');
const TEXT_TYPES = { email: 'textbox', tel: 'textbox', text: 'textbox', url: 'textbox', search: 'searchbox' };
const INPUT_TYPES = { button: 'button', image: 'button', reset: 'button', submit: 'button', checkbox: 'checkbox', radio: 'radio', range: 'slider', number: 'spinbutton' };
const SCOPES = { row: 'rowheader' };
/** The role that an element has by what it is: its name, or what its attributes make of it. */
const NATIVE_ROLES = {
  ...Object.fromEntries(['article', 'blockquote', 'button', 'caption', 'code', 'dialog', 'figure', 'main', 'mark', 'math', 'meter', 'option', 'strong', 'table', 'time'].map((name) => [name, name])),
  ...Object.fromEntries(['b', 'bdo', 'data', 'div', 'hgroup', 'i', 'pre', 'q', 'samp', 'small', 'span', 'u'].map((name) => [name, 'generic'])),
  ...Object.fromEntries(['h1', 'h2', 'h3', 'h4', 'h5', 'h6'].map((name) => [name, 'heading'])),
  ...Object.fromEntries(['address', 'details', 'fieldset', 'optgroup'].map((name) => [name, 'group'])),
  ...{ header: 'banner', footer: 'contentinfo', aside: 'complementary', nav: 'navigation', ul: 'list', ol: 'list', menu: 'list', li: 'listitem', datalist: 'listbox' },
  ...{ dd: 'definition', dt: 'term', dfn: 'term', del: 'deletion', ins: 'insertion', em: 'emphasis', sub: 'subscript', sup: 'superscript', p: 'paragraph', hr: 'separator' },
  ...{ output: 'status', progress: 'progressbar', textarea: 'textbox', tr: 'row', thead: 'rowgroup', tbody: 'rowgroup', tfoot: 'rowgroup' },
  a: (element) => (element.hasAttribute('href') ? 'link' : 'generic'),
  area: (element) => (element.hasAttribute('href') ? 'link' : 'generic'),
  form: (element) => (isLabelledAs(element) || element.hasAttribute('name') ? 'form' : null),
  img: (element) => (element.getAttribute('alt') === '' ? 'presentation' : 'img'),
  input: (element) => (TEXT_TYPES[element.type] ? (element.hasAttribute('list') ? 'combobox' : TEXT_TYPES[element.type]) : (INPUT_TYPES[element.type] ?? null)),
  section: (element) => (isLabelledAs(element) ? 'region' : 'generic'),
  select: (element) => (element.multiple || element.size > 1 ? 'listbox' : 'combobox'),
  td: (element) => (['grid', 'treegrid'].includes(element.closest('table')?.getAttribute('role')) ? 'gridcell' : 'cell'),
  th: (element) => SCOPES[element.getAttribute('scope')] ?? 'columnheader',
};
/** The elements that HTML has for a role, as an error names them. */
const NATIVE_ELEMENTS = {};

const nativeRoleOf = (element) => {
  const role = NATIVE_ROLES[nameOf(element)];
  return (typeof role === 'function' ? role(element) : role) ?? null;
};
const roleOf = (element) => {
  const said = tokensOf(element).find((token) => ROLES.has(token));
  return said ? { role: said, isNative: false } : { role: nativeRoleOf(element), isNative: true };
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
    const labels = [...(element.labels ?? [])].map((label) => partOf(label, { ...how, isNested: true, isReferred: false, isLabel: true })).filter(Boolean);
    return labels.length ? labels.join(' ') : null;
  };
  const partOf = (node, how) => {
    if (seen.has(node)) return '';
    if (!isElement(node)) return node.nodeType === 3 ? node.textContent : '';
    const { isNested = false, isReferred = false, isShown = true } = how;
    if (isShown && isNested && isKeptFromTree(node) && !isReferred) return '';
    const { role } = roleOf(node);
    if (!how.isInReference) {
      const labels = referred(node, 'aria-labelledby');
      if (labels.length) return labels.map((label) => partOf(label, { isNested: true, isReferred: true, isInReference: true, isShown: !isKeptFromTree(label) })).join(' ');
    }
    const label = (node.getAttribute('aria-label') ?? '').trim();
    if (label && (!isNested || valueOf(node, role, how) === null || isReferred)) {
      if (!isReferred) seen.add(node);
      return label;
    }
    if (!['none', 'presentation'].includes(role)) {
      const text = ofHost(node, how);
      if (text !== null) {
        seen.add(node);
        return text;
      }
    }
    if (isNested) {
      const value = valueOf(node, role, how);
      if (value !== null) {
        seen.add(node);
        return value;
      }
    }
    if (isNested || NAMED_BY_CONTENT.has(role)) {
      seen.add(node);
      const text = contentOf(node, how);
      if (isNested || text.trim()) return text;
    }
    return isNested ? '' : node.getAttribute('title') ?? '';
  };
  return tidy(partOf(root, {}));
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

const readMore = (name) => `\n\nhttps://on.cypress.io/${name.toLowerCase()}`;
const accepts = {
  getByRole: ['name', 'hidden', 'native', 'timeout', 'log', 'includeShadowDom'],
  getByText: ['exact', 'timeout', 'log', 'includeShadowDom'],
  getByLabelText: ['exact', 'timeout', 'log', 'includeShadowDom'],
};
const checkOwnOptions = (name, options) => {
  if (options === null || typeof options !== 'object' || isRegExp(options) || Array.isArray(options)) stop(`\`cy.${name}()\` only accepts an options object as its second argument. You passed: \`${describeSubject(options)}\`${readMore(name)}`);
};
const checkSwitch = (name, options, option) => {
  if (options[option] !== undefined && typeof options[option] !== 'boolean') stop(`\`cy.${name}()\` only accepts a \`boolean\` for its \`${option}\` option. You passed: \`${describeSubject(options[option])}\`${readMore(name)}`);
};

/** Where such a query looks, and all that is there. */
const placeOf = (command, options) => {
  const { isFirst } = command;
  const shadows = goesIntoShadows(options);
  return (subject) => {
    const from = isFirst ? (state.within?.() ?? $(page.document.body)) : isWindow(subject) ? $(subject.document) : isJQuery(subject) ? subject : $(subject);
    command.from = (isFirst && !state.within) || !isElement(from[0]) ? null : from;
    return select('*', from, shadows).toArray();
  };
};
const places = (command) => (command.from ? ` within the element: ${describeElements(command.from)}` : '');
/** Says what was looked for where nothing was found, or where something should not have been. */
const sayIn = (command, name, what, more = () => '') => {
  command.set('onFail', (error) => {
    if (/never found it/.test(error.message)) error.message = `Expected to find ${what}${places(command)}, but never did.${more()}${readMore(name)}`;
    else if (/not to exist in the DOM/.test(error.message)) error.message = `Expected not to find ${what}${places(command)}, but continuously found it.${readMore(name)}`;
    return error;
  });
};
