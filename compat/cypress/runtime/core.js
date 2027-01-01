// The queue: commands wait in line, and each knows what the one before it gave.

const REPEATS = [0, 4, 8, 12, 16];

const state = {
  /** `this` of the test that runs. */
  context: null,
  /** The test or hook that runs, and the test it is about. */
  runnable: null,
  test: null,
  /** For each chain what its last action gave, and the queries since. */
  subjects: new Map(),
  aliases: new Map(),
  /** The elements that queries stay in. */
  within: null,
  /** The commands that have begun and not ended, the innermost last. */
  running: [],
  queue: [],
  /** What the test did so far, or the hook that runs. */
  steps: [],
  /** Set while a callback of `should` runs, where commands make no sense. */
  isAsserting: false,
  /** What was asked for last and not found. */
  missing: null,
  /** Ends the test from outside its commands. */
  interrupt: null,
  /** What `cy.state` and plugins keep here. */
  extra: {},
};

const commands = new Map();
const cy = {};
let chains = 0;
/** Whether somebody watches the test while it runs. */
let follows = Boolean(window === window.top && window.__everytest_given.follows);

class Command {
  constructor(name, args, chain, isFirst) {
    Object.assign(this, { name, args, chain, isFirst, id: `command-${++chains}`, nested: [], assertions: [], extra: {} });
    // Where the test wrote it.
    this.written = new Error();
  }
  get(name) {
    const known = { name: this.name, args: this.args, chainerId: this.chain, prevSubject: this.subject, subject: this.subject, id: this.id };
    if (name === undefined) return { ...known, ...this.extra };
    return name in this.extra ? this.extra[name] : known[name];
  }
  set(name, value) {
    Object.assign(this.extra, typeof name === 'object' ? name : { [name]: value });
    return this;
  }
  get definition() {
    return commands.get(this.name);
  }
  get timeout() {
    return this.extra.timeout ?? setting('defaultCommandTimeout');
  }
}

/** What a command answers right away: more commands can follow. */
class Chainer {
  constructor(id = `chain-${++chains}`) {
    this.chainerId = id;
    this.firstCall = true;
    this.specWindow = window;
  }
}

const enqueue = (name, args, chainer, isFirst) => {
  if (!state.runnable) {
    stop(`Cannot call \`cy.${name}()\` outside a running test.\n\nThis usually happens when you accidentally write commands outside an \`it(...)\` test.\n\nIf that is the case, just move these commands inside an \`it(...)\` test.\n\nCheck your test file for errors.`);
  }
  if (state.isAsserting) {
    stop('`cy.should()` failed because you invoked a command inside the callback. `cy.should()` retries the inner function, which would result in commands being added to the queue multiple times. Use `cy.then()` instead of `cy.should()`, or move any commands outside the callback function.\n\nThe command invoked was:\n\n  > `cy.' + name + '()`', { isFinal: true });
  }
  const command = new Command(name, args, chainer.chainerId, isFirst);
  const inside = state.running.at(-1);
  (inside ? inside.nested : state.queue).push(command);
  tell('command:enqueued', { name, args });
  state.wake?.();
  return chainer;
};

const defineOn = (name) => {
  Chainer.prototype[name] = function (...args) {
    return enqueue(name, args, this, false);
  };
  cy[name] = (...args) => enqueue(name, args, new Chainer(), true);
};

/**
 * Makes a command known. `subject`: false for one that begins a chain, true for one that needs something before it,
 * 'optional', or the kinds of things it needs. A query answers a function that is asked again and again.
 */
const define = (name, definition) => {
  commands.set(name, { subject: false, isQuery: false, ...definition });
  defineOn(name);
};

const query = (names, run, more) => {
  for (const name of [names].flat()) define(name, { isQuery: true, subject: false, run, isOwn: true, ...more });
};
const action = (names, run, more) => {
  for (const name of [names].flat()) define(name, { subject: true, run, isOwn: true, ...more });
};
const parent = (names, run, more) => action(names, run, { subject: false, ...more });

// --- subjects ---

const chainOf = (id) => {
  if (!state.subjects.has(id)) state.subjects.set(id, [undefined]);
  return state.subjects.get(id);
};
const subjectOf = (chain) => chain.slice(1).reduce((subject, ask) => ask(subject), chain[0]);

const isShadow = (value) => value?.nodeType === 11 && Boolean(value.host);
const KINDS = {
  element: (value) => isElements(value),
  document: (value) => {
    const one = isJQuery(value) ? value[0] : value;
    return isDocument(one) || isShadow(one);
  },
  window: (value) => isWindow(value) || (isJQuery(value) && isWindow(value[0])),
};

const describeSubject = (value) => {
  if (isElements(value)) return describeElements(value);
  if (typeof value === 'function') return 'function';
  try {
    return typeof value === 'string' ? value : chai.util.inspect(value);
  } catch {
    return String(value);
  }
};

/** Checks that a command can do something with what is before it. */
const checkSubject = (command, subject) => {
  const { name } = command;
  const kinds = command.definition.subject;
  if (kinds === true || kinds === false) return;
  const wanted = [kinds].flat().filter((kind) => kind !== 'optional');
  if (!wanted.length || ([kinds].flat().includes('optional') && !isDefined(subject))) return;
  if (wanted.some((kind) => KINDS[kind]?.(subject))) return;
  const last = previousName(command);
  stop(
    `\`cy.${name}()\` failed because it requires ${wanted.map((kind) => (kind === 'element' ? 'a DOM element' : wanted.length > 1 ? kind : `a \`${kind}\``)).join(', ').replace(/, (?=[^,]*$)/, ' or ')}.\n\nThe subject received was:\n\n  > \`${describeSubject(subject)}\`\n\nThe previous command that ran was:\n\n  > \`cy.${last}()\``,
  );
};

const previousName = (command) => command.before?.name ?? 'then';

/** Elements must still be on the page before something is done to them. */
const checkAttached = (command, subject) => {
  if (!isElements(subject) || !subject.length) return;
  const all = subject.jquery ? subject.toArray() : [subject].flat();
  if (all.every(isAttached)) return;
  stop(
    `\`cy.${command.name}()\` failed because the page updated as a result of this command, but you tried to continue the command chain. The subject is no longer attached to the DOM, and Cypress cannot requery the page after commands such as \`cy.${command.name}()\`.\n\nCommon situations why this happens:\n  - Your JS framework re-rendered asynchronously\n  - Your app code reacted to an event firing and removed the element\n\nYou can typically solve this by breaking up a chain. For example, rewrite:\n\n> \`cy.get('button').click().should('have.class', 'active')\`\n\nto\n\n> \`cy.get('button').as('btn').click()\`\n> \`cy.get('@btn').should('have.class', 'active')\``,
  );
};

// --- asking again ---

const wait = (ms) => new Promise((resolve) => pristine.setTimeout(resolve, ms));

/** Cypress looks only now and then whether something holds, so a page has had this long to go on before the next command, in milliseconds. */
const pace = () => (isVersion(16) ? 25 : 40);

/** Lets the page do what it has to before anything else happens. */
const breathe = () =>
  new Promise((resolve) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => {
      port1.close();
      resolve();
    };
    port2.postMessage(null);
  });

/**
 * Asks until nothing is thrown, or the time is up. Answers what was said.
 * `onFail` can put the last error in better words.
 */
const retry = async (ask, timeout, { onFail } = {}) => {
  const run = state.run;
  const started = pristine.now();
  for (let turn = 0; ; turn++) {
    if (state.run !== run) return new Promise(() => {});
    await page.stable();
    try {
      return await ask();
    } catch (thrown) {
      let error = toError(thrown);
      if (error.isFinal || error.isMissing) throw error;
      const passed = pristine.now() - started;
      if (passed >= timeout) {
        error = onFail?.(error) ?? error;
        const message = String(error.message);
        throw message.startsWith('Timed out retrying') || !timeout ? error : reworded(error, `Timed out retrying after ${timeout}ms: ${message}`);
      }
      await wait(Math.max(0, Math.min(REPEATS[Math.min(turn, REPEATS.length - 1)], timeout - passed)));
    }
  }
};

// --- running ---

const isAssertion = (command) => command?.name === 'should' || command?.name === 'and';

/** The assertions right behind a command, which are a part of it: for the last one in a callback, also those behind the callback. */
const assertionsBehind = (list, at) => {
  const found = [];
  let next = at + 1;
  for (; isAssertion(list[next]) && list[next].chain === list[at].chain; next++) found.push(list[next]);
  return next === list.length && list.behind ? [...found, ...list.behind()] : found;
};

/** Runs the assertions on `subject`, and answers what the last one gave. */
const hold = (assertions, subject, command) => {
  command.said = state.said = [];
  try {
    for (const assertion of assertions) {
      assertion.before = command;
      command.holds = { assertion, subject };
      subject = assertion.definition.check(assertion, subject);
    }
    return subject;
  } finally {
    state.said = null;
  }
};

/** Whether the test itself says something about how many there are, or whether there is one. */
const asksForExistence = (assertions) =>
  assertions.some(({ args: [chainer] }) => typeof chainer === 'string' && /(^|\.)(exist|length|lengthOf|undefined|null)(\.|$)|^be\.(undefined|null)$/.test(chainer));

const runQuery = async (command, list, at) => {
  const chain = chainOf(command.chain);
  const { definition } = command;
  const assertions = assertionsBehind(list, at);
  command.assertions = assertions;
  const ask = definition.run.apply(command, command.args);
  if (isPromise(ask)) stop(`\`cy.${command.name}()\` failed because it is a query that returned a promise. Queries must be synchronous functions.`);
  if (typeof ask !== 'function') stop(`\`cy.${command.name}()\` failed because it is a query that did not return a function.`);
  const { within } = state;
  const step = (subject) => {
    const outside = state.within;
    state.within = within;
    try {
      return ask.call(command, subject);
    } finally {
      state.within = outside;
    }
  };
  step.label = `${command.name}(${command.args.filter((one) => ['string', 'number'].includes(typeof one) || isRegExp(one)).join(', ')})`;
  chain.push(step);
  const mayBeNothing = command.extra.ensureExistenceFor === false || asksForExistence(assertions);
  let base;
  const result = await retry(
    () => {
      base = subjectOf(chain);
      command.found = base;
      // What is said right behind it is asked first, as some of it holds for nothing too.
      if (!mayBeNothing && !assertions.length) checkExistence(command, base, chain);
      if (assertions.length && !asksForExistence(assertions)) checkAttached(assertions[0], base);
      try {
        return [hold(assertions, base, command)];
      } catch (error) {
        const { assertion, subject } = command.holds;
        if (!mayBeNothing || subject === null || !asksForExistence([assertion])) checkExistence(command, base, chain);
        throw error;
      }
    },
    command.timeout,
    { onFail: (error) => command.extra.onFail?.(error) ?? error },
  );
  assertions.forEach((assertion) => (assertion.isDone = true));
  [command.subject] = result;
  if (result[0] !== base) state.subjects.set(command.chain, [result[0]]);
};

/** Where nobody says otherwise, elements that are asked for have to be there. */
const checkExistence = (command, subject, chain) => {
  if (command.extra.ensureExistenceFor === 'dom' || command.extra.ensureExistenceFor === undefined) {
    if (isJQuery(subject) && !subject.length) {
      state.missing = command.args[0];
      stop(notFound(command, chain), { name: 'AssertionError' });
    }
    if (isJQuery(subject) && command.definition.isOwn !== true && !subject.toArray().every(isAttached)) stop('The element is no longer attached to the DOM.');
  }
};

const notFound = ({ args }, chain) => {
  const before = chain.slice(1, -1).map(({ label }) => label);
  const from = before.length ? `${chain[0] === undefined ? 'cy' : describeSubject(chain[0])}.${before.join('.')}` : isElements(chain[0]) ? describeElements(chain[0]) : '';
  const wanted = args.filter((one) => ['string', 'number'].includes(typeof one)).join(', ');
  return `Expected to find element: \`${wanted}\`, but never found it.${from ? ` Queried from:\n\n              > ${from}` : ''}`;
};

const MIXED = (name, value) =>
  `\`cy.${name}()\` failed because you are mixing up async and sync code.\n\nIn your callback function you invoked 1 or more cy commands but then returned a synchronous value.\n\nCypress commands are asynchronous and it doesn't make sense to queue cy commands and yet return a synchronous value.\n\nYou likely forgot to properly chain the cy commands using another \`cy.then()\`.\n\nThe value you synchronously returned was: \`${describeSubject(value)}\``;

/** Runs a command that does something once, with whatever it puts in line itself. */
/** An element never goes on as it is. */
const handedOn = (value) => (isElement(value) || (Array.isArray(value) && isElement(value[0])) ? $(value) : value);

/** `its`, `invoke` and assertions behind `wrap` hand on the element itself, and most commands fail on it in Cypress too. */
const TAKES_BARE = ['within', 'scrollTo', 'screenshot'];
const refuseBare = (name) =>
  stop(`\`cy.${name}()\` failed because it was given an element itself, and not one in jQuery, as \`cy.its()\`, \`cy.invoke()\` and the assertions behind \`cy.wrap()\` hand it on. Cypress fails here too.\n\nWrap it before:\n\n  > \`.then((element) => cy.wrap(element)).${name}()\``, { isFinal: true });

const runAction = async (command, list, at) => {
  const { definition, name, args } = command;
  const chain = chainOf(command.chain);
  const hasSubject = definition.subject !== false && !(command.isFirst && definition.subject === 'optional');
  if (command.isFirst && definition.subject !== false && ![definition.subject].flat().includes('optional')) childAlone(command);
  let subject;
  if (hasSubject) {
    const now = () => {
      const given = subjectOf(chain);
      if (!isElement(given) || !definition.isOwn || ![definition.subject].flat().includes('element')) return given;
      if (!TAKES_BARE.includes(name) || (name === 'scrollTo' && !isVersion(16))) refuseBare(name);
      return $(given);
    };
    subject = definition.retries ? undefined : now();
    // One that is only remembered had it then, and the page has moved on.
    if (!definition.retries && !command.isRemembered) {
      checkSubject(command, subject);
      if (![definition.subject].flat().includes('optional') || isElements(subject)) if (definition.subject !== true || !definition.isOwn) checkAttached(command, subject);
    }
    command.ask = () => {
      const asked = now();
      checkSubject(command, asked);
      checkAttached(command, asked);
      return asked;
    };
  }
  command.subject = subject;
  command.assertions = assertionsBehind(list, at);
  if (definition.passesOn) command.nested.behind = () => assertionsBehind(list, at);
  state.running.push(command);
  let gives;
  let inner = [];
  try {
    const given = [definition.subject !== false && !definition.retries ? [subject] : [], args].flat(1);
    const start = () => definition.run.apply(definition.isOwn ? command : state.context, given);
    const runsAgain = (name === 'then' || name === 'spread') && !mountOf(command);
    let result = runsAgain ? journal.runAgain(start, true) : start();
    const isAsync = isPromise(result);
    if (isAsync && runsAgain) journal.cannotRepeat = true;
    if (journal.settled) await journal.settled.finally(() => (journal.settled = null));
    if (isAsync) result = await limited(result, command);
    const hasCommands = command.nested.length > 0;
    if (!definition.isOwn && isAsync && hasCommands) {
      stop(`Cypress detected that you returned a promise from a command while also invoking one or more cy commands in that promise.\n\nThe command that returned the promise was:\n\n  > \`cy.${name}()\`\n\nThe cy command you invoked inside the promise was:\n\n  > \`cy.${command.nested[0].name}()\`\n\nBecause Cypress commands are already promise-like, you don't need to wrap them or return your own promise.\n\nCypress will resolve your command with whatever the final Cypress command yields.\n\nThe reason this is an error instead of a warning is because Cypress internally queues commands serially whereas Promises execute as soon as they are invoked. Attempting to reconcile this would prevent Cypress from ever resolving.`);
    }
    if (hasCommands && isDefined(result) && !(result instanceof Chainer) && result !== cy && !isAsync) stop(MIXED(name, result));
    inner = command.nested;
    gives = result;
  } finally {
    state.running.pop();
  }
  if (inner.length) {
    const last = await runList(inner, command);
    // Assertions that the last one inside has taken decide what it is about from there on.
    const isTaken = definition.passesOn && assertionsBehind(list, at).some(({ isDone }) => isDone);
    const from = gives instanceof Chainer && !isTaken ? gives.chainerId : last;
    // What is behind it goes on from there, and may ask again what was asked inside.
    if (!command.keepsChain) state.subjects.set(command.chain, command.keeps === undefined ? [...chainOf(from)] : [command.keeps]);
  } else if (!command.keepsChain) {
    if (gives instanceof Chainer) state.subjects.set(command.chain, [...chainOf(gives.chainerId)]);
    else {
      const given = command.keeps !== undefined ? command.keeps : gives === undefined ? subject : gives;
      state.subjects.set(command.chain, [definition.isBareToAssertions && assertionsBehind(list, at).length ? given : handedOn(given)]);
    }
  }
  journal.acted(command);
  const open = assertionsBehind(list, at).filter(({ isDone }) => !isDone);
  if (open.length) await runAssertions(command, open);
};

/** Assertions behind something that is not asked again: what it gave is looked at until they hold, but only once behind a callback or a command of the project. */
const runAssertions = async (command, assertions) => {
  await journal.goLive();
  const chain = chainOf(command.chain);
  const { looksOnce } = command.definition;
  let base;
  const result = await retry(() => {
    base = subjectOf(chain);
    if (!asksForExistence(assertions)) checkAttached(assertions[0], base);
    return [hold(assertions, base, command)];
  }, looksOnce === 'always' || (looksOnce && !command.nested.length) ? 0 : (command.extra.timeout ?? setting('defaultCommandTimeout')));
  assertions.forEach((assertion) => (assertion.isDone = true));
  if (result[0] !== base) state.subjects.set(command.chain, [result[0]]);
};

/** For what is fetched: it is fetched again until the assertions behind it hold. */
const refetch = async (command, fetch, timeout, onFail) => {
  const { assertions } = command;
  const [value] = await retry(async () => [hold(assertions, await fetch(asksForExistence(assertions)), command)], timeout, { onFail });
  assertions.forEach((assertion) => (assertion.isDone = true));
  command.keeps = value;
  return value;
};

/** `cy.retry`, with which commands of plugins ask again themselves: what went wrong last is in `options.error`. */
const askAgain = async (ask, options = {}) => {
  const command = state.running.at(-1);
  const { run } = state;
  const now = pristine.now();
  const timeout = options.timeout ?? setting('defaultCommandTimeout');
  options._start ??= now;
  options.total = now - options._start;
  if (options.total >= timeout) {
    const error = toError(options.error ?? '');
    throw reworded(error, `Timed out retrying after ${timeout}ms: ${error.message}`);
  }
  // From here on it is the plugin that counts the time.
  if (command) command.until = options._start + timeout + command.timeout;
  await wait(options.interval ?? REPEATS.at(-1));
  await page.stable();
  return state.run === run ? ask() : new Promise(() => {});
};

/** `cy.verifyUpcomingAssertions`: holds what is said behind a command of a plugin against `subject`, and lets the plugin find another one until it holds. */
const verifyUpcoming = async (subject, options = {}, { onRetry, onFail, ensureExistenceFor = 'dom' } = {}) => {
  const command = state.running.at(-1);
  // Commands that it has put in line stand between it and what is said behind.
  const assertions = command.nested.length ? [] : command.assertions;
  await null;
  try {
    if (ensureExistenceFor === 'dom' && !asksForExistence(assertions) && isJQuery(subject)) {
      if (!subject.length) stop(`Expected to find element: \`${subject.selector ?? ''}\`, but never found it.`, { name: 'AssertionError' });
      checkAttached(command, subject);
    }
    const given = hold(assertions, subject, command);
    assertions.forEach((assertion) => (assertion.isDone = true));
    if (assertions.length) command.keeps = given;
    return subject;
  } catch (thrown) {
    const error = toError(thrown);
    if (error.isFinal || error.isMissing) throw error;
    onFail?.call(command, error, false, assertions);
    options.error = error;
    if (!onRetry) throw error;
    return askAgain(onRetry, options);
  }
};

/** Waits for a promise no longer than the command may take. */
const limited = (promise, command) => {
  const limit = command.limit ?? command.timeout;
  if (command.limit === Infinity) return promise;
  return new Promise((resolve, reject) => {
    let timer;
    const expire = () => {
      const left = (command.until ?? 0) - pristine.now();
      if (left > 0) timer = pristine.setTimeout(expire, left);
      else reject(new CypressError(command.expired?.(limit) ?? `\`cy.${command.name}()\` timed out after waiting \`${limit}ms\`.\n\nYour callback function returned a promise that never resolved.\n\nThe callback function was:\n\n${command.args.find((one) => typeof one === 'function') ?? ''}`));
    };
    timer = pristine.setTimeout(expire, limit);
    Promise.resolve(promise).then(resolve, reject).finally(() => pristine.clearTimeout(timer));
  });
};

const childAlone = ({ name, args }) =>
  isVersion(16)
    ? stop(`\`cy.${name}()\` failed because it is not chained off a command that yields a subject.\n\n\`cy.${name}()\` runs on the subject yielded by the command it is chained off, so calling it directly off \`cy\` gives it no subject. Chain it off a command that yields a subject, such as \`cy.get()\` or \`cy.wrap()\`.`)
    : stop(`Oops, it looks like you are trying to call a child command before running a parent command.\n\nYou wrote code that looks like this:\n\n\`\`cy.${name}(${args.map((one) => (typeof one === 'string' ? `"${one}"` : describeSubject(one))).join(', ')})\`\`\n\nA child command must be chained after a parent because it operates on a previous subject.\n\nFor example - if we were issuing the child command \`click\`...\n\ncy\n  .get('button') // parent command must come first\n  .click()       // then child command comes second`);

/** How many arguments of a command are shown, where the others can be secret. */
const SHOWN = { type: 0, exec: 0, setCookie: 1, task: 1, request: 1, invoke: 1 };

const titleOf = ({ name, args, isFirst, definition }) => {
  const isHidden = SHOWN[name] === 0 || (definition?.isOwn !== true && !definition?.isQuery) || args.some((one) => one?.log === false);
  const shown = args.slice(0, SHOWN[name]).filter((one) => ['string', 'number', 'boolean'].includes(typeof one)).map((one) => JSON.stringify(one));
  const text = isHidden ? (args.length ? '…' : '') : shown.join(', ');
  return `${isFirst ? 'cy' : ''}.${name}(${text.length > 100 ? `${text.slice(0, 100)}…` : text})`;
};

let stepsTold = 0;
/** By the list of what a step holds: the number of the step, for those who follow the test. */
const numbers = new WeakMap();

/** Notes what `work` does and how long it takes, below what `into` holds. */
const noted = async (into, title, kind, work) => {
  const began = pristine.now();
  const step = { title, kind, start: performance.timeOrigin + began, duration: 0, error: null, unfinished: true, steps: [] };
  into.push(step);
  const number = follows ? ++stepsTold : 0;
  if (follows) {
    numbers.set(step.steps, number);
    say('stepBegan', { step: number, parent: numbers.get(into) ?? 0, title, kind, start: step.start });
  }
  try {
    return await work(step);
  } catch (error) {
    step.error = String(error?.message ?? error).split('\n')[0];
    throw error;
  } finally {
    step.duration = Math.round((pristine.now() - began) * 10) / 10;
    step.unfinished = false;
    if (follows) say('stepEnded', { step: number, duration: step.duration, error: step.error, kept: Boolean(step.kept) });
  }
};

/** Runs commands one after another, also those that are added meanwhile. Answers the chain of the last one. */
const runList = async (list, outer) => {
  const run = state.run;
  let last = outer?.chain;
  if (outer) endInLog(outer);
  for (let at = 0; at < list.length; at++) {
    const command = list[at];
    if (state.run !== run) return new Promise(() => {});
    command.before ??= list.slice(0, at).findLast((one) => one.chain === command.chain && !isAssertion(one)) ?? list[at - 1] ?? outer;
    last = command.chain;
    const steps = outer?.step?.steps ?? state.steps;
    if (command.isDone) {
      // It held together with the command before it.
      if (!command.step) await noted(steps, titleOf(command), 'call', (step) => (command.step = step));
      continue;
    }
    state.current = command;
    await noted(steps, titleOf(command), 'call', async (step) => {
      command.step = step;
      await page.stable();
      if (!command.definition) stop(`Could not find a command for: \`${command.name}\`.`);
      if (!isAssertion(command)) await asksInLog.catchUp();
      tell('command:start', command);
      const log = logCommand(command, list[at + 1]);
      try {
        await journal.step(command, list, at, async () => {
          if (isAssertion(command)) {
            if (command.isFirst) childAlone(command);
            await runAssertions(command.before, [command, ...assertionsBehind(list, at)]);
          } else if (command.definition.isQuery) await runQuery(command, list, at);
          else await runAction(command, list, at);
        });
      } catch (error) {
        endInLog(command, error);
        log?.failed(error);
        throw error;
      }
      log?.passed();
      endInLog(command);
      command.isDone = true;
      tell('command:end', command);
      // Cypress takes its time after these, so that the page has asked by then.
      if (command.left?.point || command.left?.isThere || command.left?.event) asksInLog.mayAsk = true;
      const late = command.nested;
      if (command.definition.isQuery && late.length) await runList(late, command);
    });
  }
  return last;
};

/** Runs the queue until it is empty and `body`, which may add to it, is over. */
const drain = async (body) => {
  let isOver = !body;
  const over = body?.finally(() => {
    isOver = true;
    state.wake?.();
  });
  over?.catch(() => {});
  let at = 0;
  for (;;) {
    if (at < state.queue.length) {
      await runList(state.queue);
      at = state.queue.length;
    } else if (isOver) return body;
    else await new Promise((resolve) => (state.wake = resolve));
  }
};

/** Begins a hook or a test with an empty line. */
const freshQueue = () => {
  state.run = {};
  state.queue = [];
  state.running = [];
  state.subjects = new Map();
  state.within = null;
  state.isAsserting = false;
  state.wake = null;
  state.current = null;
};
