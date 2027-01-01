// What `expect`, `should` and `and` can say, and how they say it.

const { Assertion } = chai;
const flagOf = (assertion, name, value) => (value === undefined ? chai.util.flag(assertion, name) : chai.util.flag(assertion, name, value));

const shownInMessages = (value) => {
  if (isJQuery(value) || isElement(value) || isDocument(value) || isWindow(value)) return `'${describeElements(value)}'`;
  return null;
};

/** Writes a value as Cypress does. */
const shownAs = (value, depth = 2, around = []) => {
  if (value === null || ['undefined', 'boolean', 'symbol', 'bigint'].includes(typeof value)) return String(value);
  if (typeof value === 'number') return Object.is(value, -0) ? '-0' : String(value);
  if (typeof value === 'string') return `'${JSON.stringify(value).slice(1, -1).replaceAll("'", String.raw`\'`).replaceAll(String.raw`\"`, '"')}'`;
  const known = shownInMessages(value);
  if (known) return known.slice(1, -1);
  if (around.includes(value)) return '[Circular]';
  const kind = Object.prototype.toString.call(value).slice(8, -1);
  const keys = Object.keys(value);
  const names = typeof value === 'function' ? `[Function${value.name ? `: ${value.name}` : ''}]` : { RegExp: () => String(value), Date: () => value.toUTCString(), Error: () => `[${Error.prototype.toString.call(value)}]` }[kind]?.();
  if (names && !keys.length) return names;
  const isList = Array.isArray(value);
  if (depth < 0) return isList ? '[Array]' : '[Object]';
  const within = [...around, value];
  const parts = isList ? Array.from(value, (one, index) => (index in value ? shownAs(one, depth - 1, within) : '')) : [];
  for (const key of keys) {
    if (isList && /^\d+$/.test(key)) continue;
    const { get, set } = Object.getOwnPropertyDescriptor(value, key) ?? {};
    const shown = get ? (set ? '[Getter/Setter]' : '[Getter]') : set ? '[Setter]' : shownAs(value[key], depth - 1, within);
    parts.push(`${/^[a-z_]\w*$/i.test(key) ? key : shownAs(key)}: ${shown}`);
  }
  const [open, close] = isList ? ['[', ']'] : ['{', '}'];
  if (!parts.length) return `${open}${close}`;
  if (names) parts.unshift(names);
  return parts.reduce((sum, part) => sum + part.length + 1, 0) > 60 ? `${open} ${parts.join(',\n  ')} ${close}` : `${open} ${parts.join(', ')} ${close}`;
};
/** The same, or only what kind of thing it is when that is long. */
const shownShort = (value) => {
  const text = shownAs(value);
  if (text.length < chai.config.truncateThreshold || !chai.config.truncateThreshold) return text;
  if (typeof value === 'function') return value.name ? `[Function: ${value.name}]` : '[Function]';
  if (Array.isArray(value)) return `[ Array(${value.length}) ]`;
  if (Object.prototype.toString.call(value) !== '[object Object]') return text;
  const keys = Object.keys(value);
  return `{ Object (${keys.length > 2 ? `${keys.slice(0, 2).join(', ')}, ...` : keys.join(', ')}) }`;
};
Object.assign(chai.util, {
  inspect: (value) => shownAs(value),
  objDisplay: shownShort,
  getMessage(assertion, given) {
    const [, message, negated, expected] = given;
    const words = flagOf(assertion, 'negate') ? negated : message;
    const text = String((typeof words === 'function' ? words() : words) ?? '')
      .replaceAll('#{this}', () => shownShort(flagOf(assertion, 'object')))
      .replaceAll('#{act}', () => shownShort(given.length > 4 ? given[4] : assertion._obj))
      .replaceAll('#{exp}', () => shownShort(expected));
    const about = flagOf(assertion, 'message');
    return about ? `${about}: ${text}` : text;
  },
});
// Elements are written as they are elsewhere, not with all they hold.
const plainAssert = Assertion.prototype.assert;
Assertion.prototype.assert = function (holds, message, negated, expected, actual, showsDiff) {
  const isNegated = flagOf(this, 'negate');
  const isRight = Boolean(isNegated ? !holds : holds);
  sayInLog(this, isRight, isNegated ? negated : message, { expected, actual });
  if (isRight) return;
  const object = flagOf(this, 'object');
  const put = (text) => {
    if (typeof text === 'function') text = text();
    // What was thrown comes as text, and is not written as such.
    if (typeof actual === 'string') text = text?.replace('an error but #{act} was thrown', () => `an error but [${actual}] was thrown`);
    for (const [place, value] of [['this', object], ['exp', expected], ['act', actual ?? object]]) {
      const shown = shownInMessages(value);
      if (shown) text = text?.replaceAll(`#{${place}}`, () => shown);
    }
    return text;
  };
  plainAssert.call(this, holds, put(message), put(negated), expected, actual, showsDiff);
};

/** Says of elements what chai cannot, and leaves all else to it. */
const onElements = (name, check) => {
  const overwrite = (original) =>
    function (...given) {
      const object = flagOf(this, 'object');
      if (!isJQuery(object) && !isElement(object)) return original?.apply(this, given);
      return check.call(this, $(object), ...given);
    };
  if (name in Assertion.prototype) Assertion.overwriteMethod(name, overwrite);
  else {
    Assertion.addMethod(name, overwrite(function () {
      stop(`\`${name}\` can only be said of elements.`);
    }));
  }
};
const says = (assertion, holds, what, was = '', mayBeNothing = false, compared = null) => {
  const object = flagOf(assertion, 'object');
  // Of nothing neither this holds nor its opposite.
  if (isJQuery(object) && !object.length && !mayBeNothing) throw new chai.AssertionError(`expected 'subject' ${flagOf(assertion, 'negate') ? 'not ' : ''}to ${what}`);
  sayOf(assertion, holds, `to ${what}${was}`, `not to ${what}`, compared);
};
const sayOf = (assertion, holds, what, negated, compared) => {
  try {
    assertion.assert(holds, `expected #{this} ${what}`, `expected #{this} ${negated}`, compared?.expected, compared?.actual, true);
  } catch (error) {
    throw withCompared(error, compared);
  }
};
/** Reporters show both sides, as texts, where two values were compared. */
const withCompared = (error, compared) => {
  for (const name of ['expected', 'actual', 'showDiff']) delete error[name];
  if (!compared) return error;
  const written = (value) => (value ? chai.util.inspect(value) : value);
  return Object.assign(error, { expected: written(compared.expected), actual: written(compared.actual), showDiff: true });
};
const BUT_WAS = (what, value) => `, but the ${what} was ${chai.util.inspect(value)}`;

/** Compares, or looks inside after `contain` and `include`. */
const compares = (name, word, read, tellsWas = true) =>
  onElements(name, function ($found, wanted) {
    const value = read($found);
    const isPart = flagOf(this, 'contains');
    const holds = isPart ? String(value).includes(wanted) : value === wanted || (name === 'value' && !Array.isArray(value) && isDefined(value) && String(value) === String(wanted)) || (Array.isArray(value) && chai.util.eql(value, wanted));
    says(this, holds, `${isPart ? 'contain' : 'have'} ${word} ${chai.util.inspect(wanted)}`, tellsWas ? BUT_WAS(word, value) : '', false, isPart ? null : { expected: wanted, actual: value });
  });
compares('text', 'text', ($found) => $found.text());
compares('html', 'HTML', ($found) => $found.html());
compares('value', 'value', ($found) => $found.val());

for (const [name, word, read] of [
  ['attr', 'attribute', ($found, key) => $found.attr(key)],
  ['prop', 'property', ($found, key) => $found.prop(key)],
  ['css', 'CSS property', ($found, key) => $found.css(key)],
]) {
  onElements(name, function ($found, key, ...wanted) {
    const value = read($found, key);
    if (!wanted.length) {
      says(this, value !== undefined, `have ${word} '${key}'`);
      // What follows is about the value.
      flagOf(this, 'object', value);
      if (value === undefined) this._obj = undefined;
      return;
    }
    const about = `have ${word} '${key}' with the value ${chai.util.inspect(wanted[0])}`;
    const was = BUT_WAS('value', value);
    const isSame = value === wanted[0] || (name === 'css' && isSameStyle($found, key, value, wanted[0]));
    sayOf(this, isSame, `to ${about}${was}`, `not to ${about}${was}`, { expected: wanted[0], actual: value });
  });
}
/** A colour can be written in more than one way. */
const isSameStyle = ($found, key, value, wanted) => {
  if (typeof wanted === 'number') return value === String(wanted);
  if (typeof wanted !== 'string' || !/^#|^(rgb|hsl)a?\(/i.test(wanted) || !/color|background|fill|stroke/i.test(key)) return false;
  const probe = $found[0].ownerDocument.createElement('i');
  probe.style.color = wanted;
  const same = probe.style.color;
  return Boolean(same) && same === value;
};

onElements('data', function ($found, key, ...wanted) {
  const data = $found.data();
  const inner = new Assertion(data, flagOf(this, 'message'));
  if (flagOf(this, 'negate')) flagOf(inner, 'negate', true);
  inner.property(key, ...wanted);
  if (!wanted.length) flagOf(this, 'object', data[key]);
});
onElements('class', function ($found, name) {
  says(this, $found.hasClass(name), `have class ${chai.util.inspect(name)}`);
});
onElements('id', function ($found, id) {
  says(this, $found.prop('id') === id, `have id ${chai.util.inspect(id)}`);
});
onElements('descendants', function ($found, selector) {
  says(this, $found.has(selector).length > 0, `have descendants ${chai.util.inspect(selector)}`);
});

const STATES = {
  // Of several, one is enough for each.
  visible: ($found) => $found.is(':visible'),
  hidden: ($found) => $found.is(':hidden'),
  selected: ($found) => $found.is(':selected'),
  checked: ($found) => $found.is(':checked'),
  enabled: ($found) => $found.is(':enabled'),
  disabled: ($found) => $found.is(':disabled'),
  focus: isFocused,
  focused: isFocused,
};
function isFocused($found) {
  const [element] = $found;
  return Boolean(element) && element.getRootNode().activeElement === element;
}
for (const [name, holds] of Object.entries(STATES)) {
  Assertion.addProperty(name, function () {
    const object = flagOf(this, 'object');
    if (!isJQuery(object) && !isElement(object)) return stop(`The chai \`${name}\` assertion can only be used on elements. The subject was: \`${describeSubject(object)}\``);
    const $found = $(object);
    const why = name === 'visible' ? hiddenAmong($found) : '';
    says(this, holds($found), `be '${name === 'focus' ? 'focused' : name}'`, why);
  });
}
const hiddenAmong = ($found) => {
  const hidden = $found.toArray().find((element) => whyHidden(element));
  return hidden ? `\n\n${hiddenBecause(hidden, isModern() ? undefined : describeElements($found))}` : '';
};

Assertion.overwriteProperty('empty', (original) =>
  function () {
    const object = flagOf(this, 'object');
    if (!isJQuery(object) && !isElement(object)) return original.call(this);
    says(this, $(object).is(':empty'), "be 'empty'", '', true);
  });

Assertion.overwriteProperty('exist', (original) =>
  function () {
    const object = flagOf(this, 'object');
    if (!isJQuery(object)) return original.call(this);
    const isThere = object.length > 0 && object.toArray().every((element) => isAttached(element));
    const isNegated = Boolean(flagOf(this, 'negate'));
    const selector = state.current?.name === 'contains' ? missedBy(state.current) : state.current?.args?.[0] ?? state.current?.name;
    sayInLog(this, isThere !== isNegated, `expected ${isThere ? '#{this}' : `'${selector}'`} ${isNegated ? 'not ' : ''}to exist in the DOM`, Object.fromEntries(['expected', 'actual'].map((name) => [name, isThere ? describeElements(object) : selector])));
    if (isNegated && isThere) throw new chai.AssertionError(`Expected ${describeElements(object)} not to exist in the DOM, but it was continuously found.`);
    if (!isNegated && !isThere) throw new chai.AssertionError(state.current?.args?.length ? `Expected to find element: \`${state.current.args[0]}\`, but never found it.` : 'Expected the element to exist in the DOM, but never found it.');
  });

Assertion.overwriteMethod('match', (original) =>
  function (wanted, ...more) {
    const object = flagOf(this, 'object');
    if (typeof wanted !== 'string' || (!isJQuery(object) && !isElement(object))) return original.call(this, wanted, ...more);
    says(this, $(object).is(wanted), `match ${chai.util.inspect(wanted)}`);
  });

for (const name of ['contain', 'contains', 'include', 'includes']) {
  Assertion.overwriteChainableMethod(name, (original) =>
    function (wanted, ...more) {
      const object = flagOf(this, 'object');
      if (!name.startsWith('contain') || (!isJQuery(object) && !isElement(object))) return original.call(this, wanted, ...more);
      const isWanted = fits(wanted);
      const $all = $(object);
      says(this, $all.toArray().some((element) => isWanted(element)), `contain ${chai.util.inspect(wanted)}`);
    }, (original) =>
    function () {
      original.call(this);
    });
}

for (const name of ['length', 'lengthOf']) {
  Assertion.overwriteChainableMethod(name, (original) =>
    function (wanted, ...more) {
      const object = flagOf(this, 'object');
      if (!isJQuery(object)) return original.call(this, wanted, ...more);
      if (typeof wanted !== 'number') stop(`You must provide a valid number to a \`length\` assertion. You passed: \`${wanted}\``);
      const { length } = object;
      const holds = (length === wanted) !== Boolean(flagOf(this, 'negate'));
      sayInLog(this, holds, `expected #{this} ${flagOf(this, 'negate') ? 'not ' : ''}to have a length of #{exp} but got #{act}`, { expected: wanted, actual: length });
      if (holds) return;
      throw withCompared(new chai.AssertionError(`${length > wanted ? 'Too many' : 'Not enough'} elements found. Found '${length}', expected '${wanted}'.`), { expected: wanted, actual: length });
    }, (original) =>
    function () {
      original.call(this);
    });
}

// Spies and stubs.
const shownInCall = (value) => {
  if (typeof value === 'string') return JSON.stringify(value);
  if (Array.isArray(value)) return `[${value.map(shownInCall).join(', ')}]`;
  if (value && Object.getPrototypeOf(value) === Object.prototype) return `{${Object.entries(value).map(([name, one]) => `${name}: ${shownInCall(one)}`).join(', ')}}`;
  return chai.util.inspect(value);
};
const callsOf = (spy) => (spy.callCount ? `\n\n    The following calls were made:\n\n    ${spy.getCalls().map((one) => `${nameOfSpy(spy)}(${one.args.map(shownInCall).join(', ')})${one.returnValue === undefined ? '' : ` => ${shownInCall(one.returnValue)}`}${/ at [^\n]*$/.exec(one.toString())?.[0] ?? ''}`).join('\n    ')}` : '');
const nameOfSpy = (spy) => spy.__alias ?? (spy.toString() || 'spy');
const times = (count) => ({ 0: 'never', 1: 'once', 2: 'twice', 3: 'thrice' })[count] ?? `${count} times`;
const onSpies = (name, isProperty, holds, says, showsCalls = true) => {
  const check = function (...given) {
    const spy = flagOf(this, 'object');
    if (typeof spy?.getCall !== 'function' && typeof spy?.calledWith !== 'function') throw new TypeError(`${chai.util.inspect(spy)} is not a spy or a call to a spy!`);
    const isAlways = flagOf(this, 'always') && `always${name[0].toUpperCase()}${name.slice(1)}`;
    const about = says(spy, ...given);
    const word = `${flagOf(this, 'always') ? 'always ' : ''}`;
    this.assert(holds(spy, isAlways, ...given), `expected ${nameOfSpy(spy)} to ${word}${about[0]}${showsCalls ? callsOf(spy) : ''}`, `expected ${nameOfSpy(spy)} to not ${word}${about[1] ?? about[0]}${showsCalls ? callsOf(spy) : ''}`);
  };
  if (isProperty) Assertion.addProperty(name, check);
  else Assertion.addMethod(name, check);
};
Assertion.addProperty('always', function () {
  flagOf(this, 'always', true);
});
const wasCalled = (spy) => `, but it was called ${times(spy.callCount)}`;
onSpies('called', true, (spy) => spy.called, () => ['have been called at least once, but it was never called', 'have been called']);
for (const [name, count] of [['calledOnce', 1], ['calledTwice', 2], ['calledThrice', 3]]) {
  onSpies(name, true, (spy) => spy.callCount === count, (spy) => [`have been called ${times(count).replace('once', 'once')}${wasCalled(spy)}`, `have been called ${times(count)}`]);
}
onSpies('callCount', false, (spy, _, count) => spy.callCount === count, (spy, count) => [`have been called ${times(count) === 'never' ? 'exactly 0 times' : count === 1 ? 'exactly once' : `exactly ${times(count)}`}${wasCalled(spy)}`, `have been called exactly ${times(count)}`]);
onSpies('calledWithNew', true, (spy) => spy.calledWithNew(), () => ['have been called with new']);
onSpies('calledBefore', false, (spy, _, other) => spy.calledBefore(other), (_, other) => [`have been called before ${nameOfSpy(other)}`], false);
onSpies('calledAfter', false, (spy, _, other) => spy.calledAfter(other), (_, other) => [`have been called after ${nameOfSpy(other)}`], false);
onSpies('calledOn', false, (spy, always, context) => spy[always || 'calledOn'](context), (_, context) => [`have been called with ${chai.util.inspect(context)} as this`]);
const listed = (given) => given.map(shownInCall).join(', ');
onSpies('calledWith', false, (spy, always, ...given) => spy[always || 'calledWith'](...given), (_, ...given) => [`have been called with arguments ${listed(given)}`]);
onSpies('calledWithExactly', false, (spy, always, ...given) => spy[always || 'calledWithExactly'](...given), (_, ...given) => [`have been called with exact arguments ${listed(given)}`]);
onSpies('calledOnceWith', false, (spy, _, ...given) => spy.callCount === 1 && spy.calledWith(...given), (spy, ...given) => [`have been called exactly once with arguments ${listed(given)}${spy.callCount ? '' : ', but it was never called'}`, `have been called exactly once with arguments ${listed(given)}`]);
onSpies('calledOnceWithExactly', false, (spy, _, ...given) => spy.callCount === 1 && spy.calledWithExactly(...given), (_, ...given) => [`have been called exactly once with exact arguments ${listed(given)}`]);
onSpies('calledWithMatch', false, (spy, always, ...given) => spy[always || 'calledWithMatch'](...given), (_, ...given) => [`have been called with arguments matching ${listed(given)}`]);
onSpies('returned', false, (spy, always, value) => spy[always || 'returned'](value), (_, value) => [`have returned ${chai.util.inspect(value)}`]);
onSpies('thrown', false, (spy, always, error) => spy[always ? 'alwaysThrew' : 'threw'](error), (_, error) => [`have thrown${error === undefined ? '' : ` ${chai.util.inspect(error)}`}`]);

// --- should ---

/** Finds what `have.length.gt` means, step by step. */
const apply = (subject, chainer, given) => {
  let at = new Assertion(subject).to;
  const words = chainer.split('.');
  for (const [index, word] of words.entries()) {
    const isLast = index === words.length - 1;
    if (!(word in at)) stop(`The chainer \`${word}\` was not found. Could not build assertion.`, { isFinal: true });
    const next = at[word];
    if (typeof next === 'function' && (isLast || !(next instanceof Assertion || '_obj' in next))) {
      if (!isLast) stop(`The chainer \`${word}\` was not found. Could not build assertion.`, { isFinal: true });
      const result = next.apply(at, given);
      const from = result?._obj !== undefined && result instanceof Assertion && result !== at ? result : at;
      return from;
    }
    at = next;
  }
  return at;
};

/** Chai says it differently since 14. */
const inOldWords = (ask) => {
  try {
    return ask();
  } catch (error) {
    const [, kind] = (!isVersion(14) && /the given combination of arguments \((.+) and .+\) is invalid/.exec(error.message)) || [];
    throw kind ? reworded(error, `object tested must be an array, a map, an object, a set, a string, or a weakset, but ${kind} given`) : error;
  }
};
const NOTHING_CHANGES = /^(not\.)?(have\.)?(length|lengthOf)/;
const checkAssertion = ({ args: [chainer, ...given], name }, subject) => {
  if (typeof chainer === 'function') {
    state.isAsserting = true;
    try {
      const result = chainer.call(state.context, subject);
      if (isPromise(result)) result.then(null, () => {});
    } finally {
      state.isAsserting = false;
    }
    return subject;
  }
  if (typeof chainer !== 'string') stop(`\`cy.${name}()\` must be passed a chainer or a callback. You passed: \`${describeSubject(chainer)}\``, { isFinal: true });
  const before = state.said?.length;
  const { _obj: value } = inOldWords(() => apply(subject, chainer, given));
  // Of several things that one of them says the log has the first.
  const more = state.said?.splice(before + 1) ?? [];
  if (more.length) state.said[before].rest = more.at(-1);
  // What should not be there and is not goes on as `null`.
  if (/^not(\.\w+)*\.exist$/.test(chainer) && isJQuery(subject) && !subject.length) return null;
  return NOTHING_CHANGES.test(chainer) ? subject : value;
};
define('should', { subject: true, isOwn: true, check: checkAssertion });
define('and', { subject: true, isOwn: true, check: checkAssertion });
