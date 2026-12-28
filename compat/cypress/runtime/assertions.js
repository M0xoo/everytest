// What `expect`, `should` and `and` can say, and how they say it.

const { Assertion } = chai;
const flagOf = (assertion, name, value) => (value === undefined ? chai.util.flag(assertion, name) : chai.util.flag(assertion, name, value));

const shownInMessages = (value) => {
  if (isJQuery(value) || isElement(value) || isDocument(value) || isWindow(value)) return `'${describeElements(value)}'`;
  return null;
};
// Elements are written as they are elsewhere, not with all they hold.
const plainAssert = Assertion.prototype.assert;
Assertion.prototype.assert = function (holds, message, negated, expected, actual, showsDiff) {
  const isNegated = flagOf(this, 'negate');
  if (isNegated ? !holds : holds) return;
  const object = flagOf(this, 'object');
  const put = (text) => {
    if (typeof text === 'function') text = text();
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
const says = (assertion, holds, what, was = '') => {
  assertion.assert(holds, `expected #{this} to ${what}${was}`, `expected #{this} not to ${what}`);
};
const BUT_WAS = (what, value) => `, but the ${what} was ${chai.util.inspect(value)}`;

/** Compares, or looks inside after `contain` and `include`. */
const compares = (name, word, read, tellsWas = true) =>
  onElements(name, function ($found, wanted) {
    const value = read($found);
    const isPart = flagOf(this, 'contains');
    const holds = isPart ? String(value).includes(wanted) : value === wanted || (name === 'value' && !Array.isArray(value) && isDefined(value) && String(value) === String(wanted)) || (Array.isArray(value) && chai.util.eql(value, wanted));
    says(this, holds, `${isPart ? 'contain' : 'have'} ${word} ${chai.util.inspect(wanted)}`, tellsWas ? BUT_WAS(word, value) : '');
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
    this.assert(isSame, `expected #{this} to ${about}${was}`, `expected #{this} not to ${about}${was}`);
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
  visible: ($found) => $found.toArray().every((element) => !whyHidden(element)),
  hidden: ($found) => $found.toArray().every((element) => Boolean(whyHidden(element))),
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
  return hidden ? `\n\n${hiddenBecause(hidden)}` : '';
};

Assertion.overwriteProperty('empty', (original) =>
  function () {
    const object = flagOf(this, 'object');
    if (!isJQuery(object) && !isElement(object)) return original.call(this);
    says(this, $(object).is(':empty'), "be 'empty'");
  });

Assertion.overwriteProperty('exist', (original) =>
  function () {
    const object = flagOf(this, 'object');
    if (!isJQuery(object)) return original.call(this);
    const isThere = object.length > 0 && object.toArray().every((element) => isAttached(element));
    const isNegated = flagOf(this, 'negate');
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
      if (holds) return;
      throw new chai.AssertionError(`${length > wanted ? 'Too many' : 'Not enough'} elements found. Found '${length}', expected '${wanted}'.`);
    }, (original) =>
    function () {
      original.call(this);
    });
}

// Spies and stubs.
const callsOf = (spy) => (spy.callCount ? `\n\n    The following calls were made:\n\n    ${spy.getCalls().map((one) => one.toString()).join('\n    ')}` : '');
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
const listed = (given) => given.map((one) => sinon.deepEqual && JSON.stringify(one) !== undefined && typeof one !== 'object' ? JSON.stringify(one) : chai.util.inspect(one)).join(', ');
onSpies('calledWith', false, (spy, always, ...given) => spy[always || 'calledWith'](...given), (_, ...given) => [`have been called with arguments ${listed(given)}`]);
onSpies('calledWithExactly', false, (spy, always, ...given) => spy[always || 'calledWithExactly'](...given), (_, ...given) => [`have been called with exact arguments ${listed(given)}`]);
onSpies('calledOnceWith', false, (spy, _, ...given) => spy.callCount === 1 && spy.calledWith(...given), (_, ...given) => [`have been called exactly once with arguments ${listed(given)}`]);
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
  const { _obj: value } = apply(subject, chainer, given);
  return NOTHING_CHANGES.test(chainer) ? subject : value;
};
define('should', { subject: true, isOwn: true, check: checkAssertion });
define('and', { subject: true, isOwn: true, check: checkAssertion });
