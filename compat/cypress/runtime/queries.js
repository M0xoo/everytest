// Finding elements and values.

const base = () => state.within?.() ?? $(page.document);

/** Everything in `roots` that a selector finds, looking into shadows too if it is asked to. */
const select = (selector, roots, intoShadows) => {
  let found;
  try {
    found = roots.find(selector);
  } catch (error) {
    throw Object.assign(new Error(`Syntax error, unrecognized expression: ${error.message.replace(/^.*unrecognized expression: /, '')}`), { isFinal: true });
  }
  if (!intoShadows) return found;
  const all = new Set(found.toArray());
  const visit = (node) => {
    for (const element of node.querySelectorAll('*')) {
      if (!element.shadowRoot) continue;
      for (const one of $(element.shadowRoot).find(selector).toArray()) all.add(one);
      visit(element.shadowRoot);
    }
  };
  for (const one of roots.toArray()) {
    if (one.shadowRoot) {
      for (const inner of $(one.shadowRoot).find(selector).toArray()) all.add(inner);
      visit(one.shadowRoot);
    }
    visit(one);
  }
  return $([...all]);
};
const marked = ($found, selector, startedIn) => Object.assign($found, { selector, startedIn });
const goesIntoShadows = (options) => options?.includeShadowDom ?? setting('includeShadowDom') ?? false;
const checkOptions = (name, options) => {
  if (options !== undefined && (options === null || typeof options !== 'object')) stop(`\`cy.${name}()\` only accepts an options object for its second argument. You passed ${describeSubject(options)}`);
};

query('get', function (selector, options = {}) {
  checkOptions('get', options);
  this.set('timeout', options.timeout ?? this.extra.timeout);
  if (typeof selector === 'string' && selector.startsWith('@')) return aliased(this, selector.slice(1));
  if (typeof selector !== 'string') stop('`cy.get()` can only accept a string selector as its first argument.', { isFinal: true });
  const shadows = goesIntoShadows(options);
  const within = 'withinSubject' in options ? () => (options.withinSubject ? $(options.withinSubject) : $(page.document)) : base;
  return () => {
    const roots = within();
    return marked(select(selector, roots, shadows), selector, isDocument(roots[0]) ? null : describeElements(roots));
  };
});

query('find', function (selector, options = {}) {
  this.set('timeout', options.timeout ?? this.extra.timeout);
  if (typeof selector !== 'string') stop('`cy.find()` can only accept a string selector as its first argument.', { isFinal: true });
  const shadows = goesIntoShadows(options);
  return (subject) => {
    checkSubject(this, subject);
    const roots = isJQuery(subject) ? subject : $(subject);
    return marked(select(selector, roots, shadows), selector, describeElements(roots));
  };
}, { subject: ['element', 'document', 'optional'].slice(0, 2) });

const quoted = (selector, options) => (selector === undefined || typeof selector === 'object' ? '' : selector);
/** Those that go from elements to others near them, as jQuery does. */
const walk = (names, go, { isOne = false } = {}) => {
  for (const name of [names].flat()) {
    query(name, function (...given) {
      const options = given.findLast((one) => one && typeof one === 'object' && !isJQuery(one) && !isElement(one)) ?? {};
      this.set('timeout', options.timeout ?? this.extra.timeout);
      const args = given.filter((one) => one !== options);
      return (subject) => {
        checkSubject(this, subject);
        const $from = isJQuery(subject) ? subject : $(subject);
        const $found = go ? go($from, ...args) : $from[name](...args);
        return marked($found, args.length ? args.map((one) => (typeof one === 'function' ? 'function' : isJQuery(one) || isElement(one) ? describeElements(one) : one)).join(', ') : $from.selector ?? quoted(args[0]), describeElements($from));
      };
    }, { subject: ['element', 'document'], isOne });
  }
};
walk(['children', 'closest', 'filter', 'next', 'nextAll', 'nextUntil', 'not', 'parent', 'parents', 'parentsUntil', 'prev', 'prevAll', 'prevUntil', 'siblings']);

const pick = (name, choose) =>
  query(name, function (...given) {
    const options = given.find((one) => one && typeof one === 'object') ?? {};
    this.set('timeout', options.timeout ?? this.extra.timeout);
    if (name === 'eq' && typeof given[0] !== 'number') stop(`\`cy.eq()\` must be provided an integer. You passed: \`${given[0]}\``);
    return (subject) => {
      if (!isJQuery(subject) && !isElement(subject)) return Array.isArray(subject) ? subject.at(name === 'last' ? -1 : (name === 'eq' ? given[0] : 0)) : checkSubject(this, subject);
      const $from = isJQuery(subject) ? subject : $(subject);
      return marked(choose($from, given[0]), $from.selector, $from.startedIn);
    };
  }, { subject: ['element', 'document'] });
pick('first', ($from) => $from.first());
pick('last', ($from) => $from.last());
pick('eq', ($from, index) => $from.eq(index));

query('shadow', function () {
  return (subject) => {
    checkSubject(this, subject);
    const roots = subject.toArray().map((element) => element.shadowRoot).filter(Boolean);
    if (!roots.length) stop(`Expected the subject to host a shadow root, but never found it.`);
    return marked($(roots), subject.selector);
  };
}, { subject: 'element' });

query('root', () => () => (state.within ? state.within() : $(page.document.documentElement)));

query('focused', function (options = {}) {
  this.set('timeout', options.timeout ?? this.extra.timeout);
  return () => {
    let { activeElement } = page.document;
    while (activeElement?.shadowRoot?.activeElement) ({ activeElement } = activeElement.shadowRoot);
    const $found = $(activeElement && !['body', 'html'].includes(nameOf(activeElement)) ? activeElement : []);
    return Object.assign($found, { selector: 'focused' });
  };
});

// --- by text ---

const SPACES = /[\s\u00a0]+/g;
const tidy = (text) => text.replace(SPACES, ' ').trim();
/** What an element says, without its scripts and styles. */
const textOf = (element) => {
  if (nameOf(element) === 'input' && ['submit', 'button', 'reset'].includes(element.type)) return element.value;
  if (!element.querySelector('script, style')) return element.textContent;
  const copy = element.cloneNode(true);
  copy.querySelectorAll('script, style').forEach((one) => one.remove());
  return copy.textContent;
};
const fits = (wanted, { matchCase = true } = {}) => {
  if (wanted instanceof RegExp || Object.prototype.toString.call(wanted) === '[object RegExp]') {
    const pattern = matchCase ? new RegExp(wanted.source, wanted.flags.replace('g', '')) : new RegExp(wanted.source, [...new Set(`${wanted.flags.replace('g', '')}i`)].join(''));
    return (element) => {
      // Lines and spaces count for an expression in a `pre` only.
      const text = textOf(element);
      return pattern.test(element.closest?.('pre') ? text : text.replace(SPACES, ' '));
    };
  }
  const words = matchCase ? tidy(String(wanted)) : tidy(String(wanted)).toLowerCase();
  return (element) => {
    const text = tidy(textOf(element));
    return (matchCase ? text : text.toLowerCase()).includes(words);
  };
};

const PREFERRED = ['input[type="submit"], input[type="button"], input[type="reset"]', 'button', 'a', 'label'];
/** Those that hold no other of them. */
const deepest = (all) => {
  const [first] = all;
  if (!first) return [];
  let found = first;
  for (const one of all) if (found !== one && found.contains(one)) found = one;
  return [found];
};

const findText = (roots, filter, isWanted, shadows) => {
  const within = (root, selector) => {
    const inside = select(selector, $(root), shadows).toArray();
    return isElement(root) && $(root).is(selector) ? [root, ...inside] : inside;
  };
  for (const root of roots) {
    if (filter) {
      const found = within(root, filter).filter((element) => isWanted(element));
      if (found.length) return found[0] ? [found[0]] : [];
      continue;
    }
    // The first place with these words, as far in as they go.
    const all = within(root, '*').filter((element) => !['script', 'style', 'head', 'title', 'noscript'].includes(nameOf(element)) && !element.closest('head'));
    let hit = null;
    for (const element of all) {
      if (hit && !hit.contains(element) && !(hit.getRootNode() !== element.getRootNode() && hit.shadowRoot)) break;
      if (isWanted(element)) hit = element;
    }
    if (!hit) continue;
    for (const selector of PREFERRED) {
      const above = hit.closest(selector);
      if (above && (above === root || !isElement(root) || root.contains(above))) return [above];
    }
    return [hit];
  }
  return [];
};
const containsSelector = (text, filter = '') => `${filter || ''}:cy-contains(${typeof text === 'object' ? text : JSON.stringify(String(text))})`;

query('contains', function (filter, text, options) {
  if (text === undefined || (text && typeof text === 'object' && Object.prototype.toString.call(text) !== '[object RegExp]')) [filter, text, options] = [undefined, filter, text ?? options];
  options ??= {};
  this.set('timeout', options.timeout ?? this.extra.timeout);
  const isRegex = Object.prototype.toString.call(text) === '[object RegExp]';
  if (!['string', 'number'].includes(typeof text) && !isRegex) stop('`cy.contains()` can only accept a string, number or regular expression.');
  if (text === '') stop('`cy.contains()` cannot be passed an empty string.');
  if (isRegex && options.matchCase !== undefined && /i/.test(text.flags) && options.matchCase) stop('You passed a regular expression with the case-insensitive (_i_) flag and `{ matchCase: true }` to `cy.contains()`. Those options conflict with each other, so please choose one or the other.');
  const isWanted = fits(text, options);
  const shadows = goesIntoShadows(options);
  const { isFirst } = this;
  const shown = isRegex ? String(text) : text;
  this.set('onFail', (error) => {
    if (!/never found it/.test(error.message)) return error;
    const place = filter ? ` within the selector: \`${filter}\`` : '';
    const inside = !isFirst && this.from ? ` within the element: \`${describeElements(this.from)}\`` : '';
    error.message = `Expected to find content: \`${shown}\`${inside}${inside && filter ? ` and with the selector: \`${filter}\`` : place} but never did.`;
    return error;
  });
  return (subject) => {
    const from = isFirst || !isDefined(subject) || !(isElements(subject) || isDocument(subject) || isJQuery(subject)) ? base() : isJQuery(subject) ? subject : $(subject);
    this.from = isDocument(from[0]) ? null : from;
    return marked($(findText(from.toArray(), filter, isWanted, shadows)), shown);
  };
}, { subject: 'optional' });
$.expr.pseudos['cy-contains'] = $.expr.createPseudo((text) => fits(text));

// --- values ---

const pathOf = (value) => (typeof value === 'number' ? [value] : String(value).split('.'));
const isOnElements = (subject) => isJQuery(subject);

query('its', function (name, options = {}) {
  this.set('timeout', options.timeout ?? this.extra.timeout);
  this.set('ensureExistenceFor', false);
  if (!['string', 'number'].includes(typeof name)) stop('`cy.its()` only accepts a string or a number as the first argument.');
  if (name === '') stop('`cy.its()` cannot be passed an empty string.');
  const allowsNothing = this.assertions.some(({ args: [chainer] }) => typeof chainer !== 'string' || /(undefined|null|exist|be\.ok|be\.false|eq|equal)/.test(chainer));
  return (subject) => valueAt('its', subject, name, allowsNothing);
}, { subject: true });

const valueAt = (command, subject, name, allowsNothing) => {
  if (!isDefined(subject)) stop(`\`cy.${command}()\` errored because your subject is: \`${subject}\`. You cannot ${command === 'its' ? 'access any properties such as `' + name + '`' : `invoke any functions such as \`${name}\``} on a \`${subject}\` value.\n\nIf you expect your subject to be \`${subject}\`, then add an assertion such as:\n\n\`cy.wrap(${subject}).should('be.${subject}')\``);
  const steps = pathOf(name);
  let value = subject;
  for (const [index, step] of steps.entries()) {
    const holder = value;
    value = value[step];
    if (index === steps.length - 1) break;
    if (!isDefined(value)) {
      if (allowsNothing) return undefined;
      stop(`Timed out retrying: \`cy.${command}()\` errored because the property: \`${step}\` ${step in Object(holder) ? `returned a \`${value}\` value` : 'does not exist on your subject'}. The property: \`${steps[index + 1]}\` was never accessed.`.replace(/^Timed out retrying: /, ''));
    }
  }
  if (isDefined(value) || allowsNothing) return value;
  const last = steps.at(-1);
  const holder = steps.slice(0, -1).reduce((one, step) => one?.[step], subject);
  stop(
    last in Object(holder)
      ? `\`cy.${command}()\` errored because the property: \`${last}\` returned a \`${value}\` value.\n\n\`cy.${command}()\` waited for the specified property \`${last}\` to become accessible, but it never did.\n\nIf you expect the property \`${last}\` to be \`${value}\`, then add an assertion such as:\n\n\`cy.wrap({ foo: ${value} }).its('foo').should('be.${value}')\``
      : `\`cy.${command}()\` errored because the property: \`${last}\` does not exist on your subject.\n\n\`cy.${command}()\` waited for the specified property \`${last}\` to exist, but it never did.\n\nIf you do not expect the property \`${last}\` to exist, then add an assertion such as:\n\n\`cy.wrap({ foo: 'bar' }).its('quux').should('not.exist')\``,
  );
};

query('invoke', function (first, second, ...more) {
  const hasOptions = first && typeof first === 'object';
  const options = hasOptions ? first : {};
  const [name, args] = hasOptions ? [second, more] : [first, second === undefined && !more.length ? [] : [second, ...more]];
  this.set('timeout', options.timeout ?? this.extra.timeout);
  this.set('ensureExistenceFor', false);
  if (!['string', 'number'].includes(typeof name)) stop('`cy.invoke()` only accepts a string or a number as the functionName argument.');
  let last;
  return (subject) => {
    if (last?.isWaiting) stop('waiting');
    if (last && 'value' in last) {
      const { value } = last;
      return value;
    }
    const steps = pathOf(name);
    const fn = valueAt('invoke', subject, name, false);
    if (typeof fn !== 'function') stop(`\`cy.invoke()\` errored because the property: \`${name}\` returned a \`${typeof fn}\` value instead of a function. \`cy.invoke()\` can only be used on properties that return callable functions.\n\n\`cy.invoke()\` waited for the specified property \`${name}\` to return a function, but it never did.\n\nIf you want to assert on the property's value, then switch to use \`cy.its()\` and add an assertion such as:\n\n\`cy.wrap({ foo: 'bar' }).its('foo').should('eq', 'bar')\``);
    const holder = steps.slice(0, -1).reduce((one, step) => one[step], subject);
    const result = fn.apply(holder, args);
    if (isPromise(result) && !isJQuery(result)) {
      // It is asked once, and what it promises is waited for.
      last = { isWaiting: true };
      result.then((value) => (last = { value }), (error) => (last = { get value() { throw Object.assign(toError(error), { isFinal: true }); } }));
      stop('waiting');
    }
    return isJQuery(result) && isOnElements(subject) && !result.selector ? marked(result, subject.selector) : result;
  };
}, { subject: true });
