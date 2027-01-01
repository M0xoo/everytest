// Commands about other commands and values.

const callbackOf = (name, given) => {
  const [first, second] = given;
  const [options, fn] = typeof first === 'function' ? [second && typeof second === 'object' ? second : {}, first] : [first ?? {}, second];
  if (typeof fn !== 'function') stop(`\`cy.${name}()\` must be passed a callback function.`);
  return [options, fn];
};

action('then', function (subject, ...given) {
  const [options, fn] = callbackOf('then', given);
  if (options.timeout) this.set('timeout', options.timeout);
  return fn.call(state.context, subject);
}, { subject: 'optional', looksOnce: true, passesOn: true });

action('spread', function (subject, ...given) {
  const [options, fn] = callbackOf('spread', given);
  if (options.timeout) this.set('timeout', options.timeout);
  if (typeof subject !== 'object' || typeof subject?.length !== 'number') stop('`cy.spread()` requires the existing subject be array-like.');
  return fn.apply(state.context, [...subject]);
}, { looksOnce: true, passesOn: true });

/** Runs the commands that a callback has added before anything after it. */
const runNested = async (command, body, isLast = false) => {
  const from = command.nested.length;
  let result = ['each', 'within'].includes(command.name) ? journal.runAgain(body) : body();
  if (isPromise(result) && command.name !== 'session') journal.cannotRepeat = true;
  if (isPromise(result)) result = await result;
  const added = command.nested.slice(from);
  if (isLast) added.behind = command.nested.behind;
  if (added.length) await runList(added, command);
  // A chain can be waited for like a promise, so this must not answer one.
  return result !== false;
};

action('each', async function (subject, ...given) {
  const [options, fn] = callbackOf('each', given);
  if (options.timeout) this.set('timeout', options.timeout);
  if (typeof subject !== 'object' || typeof subject?.length !== 'number') stop(`\`cy.each()\` can only operate on an array like subject. Your subject was: \`${describeSubject(subject)}\``);
  this.limit = Infinity;
  const all = isJQuery(subject) ? subject.toArray().map((one) => $(one)) : Array.from(subject);
  for (const [index, one] of all.entries()) if (!(await runNested(this, () => fn.call(state.context, one, index, subject), index === all.length - 1))) break;
  if (!this.nested.length) this.keeps = subject;
}, { looksOnce: true, passesOn: true });

action('within', async function (subject, ...given) {
  const [, fn] = callbackOf('within', given);
  if (subject.length > 1) {
    stop(`\`cy.within()\` can only be called on a single element. Your subject contained ${subject.length} elements. Narrow down your subject to a single element (using \`.first()\`, for example) before calling \`.within()\`.\n\nTo run \`.within()\` over multiple subjects, use \`.each()\`.\n\n  \`cy.get('div').each($div => {\`\n  \`  cy.wrap($div).within(() => { ... })\`\n  \`})\``);
  }
  this.limit = Infinity;
  const outside = state.within;
  const { ask } = this;
  // It is looked for again when the page has changed.
  const inside = () => {
    state.within = outside;
    try {
      const now = ask();
      return isDocument(now) ? $(now) : now;
    } finally {
      state.within = inside;
    }
  };
  state.within = inside;
  try {
    await runNested(this, () => fn.call(state.context, subject));
  } finally {
    state.within = outside;
  }
  this.keepsChain = true;
}, { subject: ['element', 'document'], looksOnce: 'always' });

parent('wrap', async function (value, options = {}) {
  if (options.timeout) this.set('timeout', options.timeout);
  this.expired = (ms) => `\`cy.wrap()\` timed out waiting \`${ms}ms\` to complete.\n\nYou called \`cy.wrap()\` with a promise that never resolved.\n\nTo increase the timeout, use \`{ timeout: number }\``;
  this.keeps = isPromise(value) && !isJQuery(value) ? await value : value;
  return this.keeps;
}, { isBareToAssertions: true });

const RESERVED = ['test', 'runnable', 'timeout', 'slow', 'skip', 'inspect', 'retries', 'currentRetry'];
const aliasNamed = (name, command = 'get') => {
  const known = state.aliases.get(name);
  if (known) return known;
  const names = [...state.aliases.keys()];
  return stop(`\`cy.${command}()\` could not find a registered alias for: \`@${name}\`.\n${names.length ? `Available aliases are: \`${names.join(', ')}\`.` : 'You have not aliased anything yet.'}`, { isFinal: true });
};

action('as', function (subject, name, options = {}) {
  if (typeof name !== 'string') stop('`cy.as()` can only accept a string.');
  if (!name.trim()) stop('`cy.as()` cannot be passed an empty string.');
  if (name.startsWith('@')) stop(`\`${name}\` cannot be named starting with the \`@\` symbol. Try renaming the alias to \`${name.slice(1)}\`, or something else that does not start with the \`@\` symbol.`);
  if (RESERVED.includes(name)) stop(`\`cy.as()\` cannot be aliased as: \`${name}\`. This word is reserved.`);
  if (options.type && !['query', 'static'].includes(options.type)) stop('`cy.as()` only accepts a `type` of `\'query\'` or `\'static\'`.');
  const { before } = this;
  const route = before?.name === 'intercept' ? before.route : null;
  if (route) route.alias = name;
  const chain = options.type === 'static' ? [subject] : [...chainOf(this.chain)];
  state.aliases.set(name, { chain, route, fileName: before?.fileName });
  state.context[name] = subject;
  root.ctx[name] = subject;
  tell('alias:registered', name);
  this.keepsChain = true;
});

/** What `cy.get('@name')` asks for. */
const aliased = (command, wanted) => {
  const [, name, index] = /^(.*?)(?:\.(all|\d+))?$/.exec(wanted);
  const alias = state.aliases.get(wanted) ?? aliasNamed(state.aliases.get(name)?.route ? name : wanted);
  if (alias.route) {
    command.set('ensureExistenceFor', false);
    const seen = () => requests.named(state.aliases.has(wanted) ? wanted : name);
    const named = (one) => (one ? requests.call(one, name) : null);
    if (index === 'all') return () => seen().map(named);
    return () => named(index ? seen()[index - 1] : seen().at(-1));
  }
  return () => {
    const subject = subjectOf(alias.chain);
    return isJQuery(subject) ? $(subject) : subject;
  };
};

parent('log', function (...given) {
  say('log', { text: given.map((one) => (typeof one === 'string' ? one : describeSubject(one))).join(', ') });
  this.keeps = null;
  return null;
});

action('wait', async function (subject, what, options = {}) {
  this.limit = Infinity;
  if (typeof what === 'number' && Number.isFinite(what)) {
    await wait(what);
    this.keepsChain = true;
    return;
  }
  const names = [what].flat();
  if (!names.length || names.some((one) => typeof one !== 'string')) {
    stop(`\`cy.wait()\` only accepts a number, an alias of a route, or an array of aliases of routes. You passed: \`${typeof what === 'number' ? what : describeSubject(what)}\``);
  }
  const waited = await Promise.all(names.map((name) => requests.next(name, options, this)));
  tellLater(this, { waited: names.map((name) => name.slice(1)).join(', ') });
  this.keeps = Array.isArray(what) ? waited : waited[0];
}, { subject: 'optional' });

action('end', function () {
  this.keeps = null;
  return null;
}, { subject: 'optional' });
for (const name of ['pause', 'debug']) {
  action(name, function () {
    // Nobody watches.
    this.keepsChain = true;
  }, { subject: 'optional' });
}
