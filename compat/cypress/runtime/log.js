// The log of commands, as plugins fill it and hear of it. Nobody sees it here.

let entries = 0;
let failures = 0;
/** The entries that others stand under, the innermost last. */
let groups = [];
const endGroup = (log) => {
  if (groups.includes(log)) groups = groups.slice(0, groups.indexOf(log));
};
const logged = (options = {}) => {
  const values = { id: `log-${location.origin}-${++entries}`, state: 'pending', ...(groups.length && { group: groups.at(-1).get('id'), groupLevel: groups.length }), ...options };
  if (values.state === 'failed') failures++;
  const log = {
    get: (name) => (name ? values[name] : values),
    set(name, value) {
      Object.assign(values, typeof name === 'object' ? name : { [name]: value });
      tell('log:changed', values, log);
      return log;
    },
    snapshot: () => log,
    error(error) {
      failures++;
      return log.set({ state: 'failed', ended: true, error, err: error });
    },
    end: () => log.set({ state: 'passed', ended: true }),
    finish: () => log.end(),
    endGroup() {
      endGroup(log);
      return log.end();
    },
    merge: () => log,
    toJSON: () => values,
    attributes: values,
  };
  tell('log:added', values, log);
  return log;
};

const inLog = (value) => {
  if (isElements(value)) return describeElements(value);
  if (typeof value === 'function') return 'function(){}';
  if (Array.isArray(value)) return value.map(inLog).join(', ');
  if (!value || typeof value !== 'object' || isRegExp(value)) return String(value);
  const names = Object.keys(value);
  return names.length > 2 ? `Object{${names.length}}` : `{${names.map((name) => `${name}: ${inLog(value[name])}`).join(', ')}}`;
};

const isLogHeard = () => isHeard('log:added') || isHeard('log:changed');
const isSeen = ($found) => $found.toArray().every((one) => !isElement(one) || !whyHidden(one));

const UNSAID = ['as', 'each', 'fixture', 'intercept', 'spread', 'spy', 'stub', 'then', 'clock', 'tick'];
const PRESSES = ['click', 'dblclick', 'rightclick'];
const OPTIONS_SHOWN = [...PRESSES, 'type', 'clear', 'check', 'uncheck', 'select', 'selectFile', 'focus', 'blur', 'submit', 'trigger', 'getByRole', 'getByText', 'getByLabelText'];
const isOptions = (value) => lodash.isPlainObject(value);
/** What the log says of a command: what it was given, without what only matters to EveryTest and Cypress themselves. */
const messageFor = ({ name, args }) => {
  if (name === 'its') return `.${args.find((one) => !isOptions(one))}`;
  if (name === 'invoke') return `.${args.find((one) => !isOptions(one))}()`;
  if (name === 'request' || name === 'within') return '';
  if (name === 'visit') return String(isOptions(args[0]) ? args[0].url : args[0]);
  if (['readFile', 'writeFile', 'screenshot', 'session'].includes(name)) return args.length && !isOptions(args[0]) ? inLog(args[0]) : '';
  if (name === 'wrap') return inLog(args[0]);
  const given = name === 'select' ? args.filter((one) => !Array.isArray(one)) : args;
  const shown = given.map((one, index) => {
    if (!isOptions(one) || index < given.length - 1 || name === 'log' || name === 'task') return inLog(one);
    const hidden = ['log', 'timeout', ...(name === 'type' && isVersion(16) ? ['delay'] : [])];
    const options = lodash.omit(one, hidden);
    return OPTIONS_SHOWN.includes(name) && Object.keys(options).length ? inLog(options) : null;
  });
  return shown.filter((one) => one !== null).join(', ');
};
const typeFor = ({ name, definition, isFirst }) => {
  if (name === 'contains') return isVersion(16) && isFirst ? 'parent' : 'child';
  if (name === 'get') return 'parent';
  if (definition.isQuery || name === 'readFile' || (isVersion(16) && /^get(All|Cookie)/.test(name))) return undefined;
  if (name === 'session' || (name === 'wait' && isFirst)) return 'parent';
  return definition.subject === false ? 'parent' : 'child';
};

const TELLS_SELECTOR = / to (exist in the DOM|contain|have a length of|have property) ?/;
/** What is said while a command waits for it can be said many times, and only the last time is told. */
const sayInLog = (assertion, holds, message, { expected, actual, ...about } = {}) => {
  if (!isLogHeard()) return;
  const object = flagOf(assertion, 'object');
  const places = { this: object, exp: expected, act: actual ?? object };
  const words = (typeof message === 'function' ? message() : message) ?? '';
  // Why it did not hold is not said where it does.
  const text = (holds ? words.replace(/,? but\b.*|\n\n {4}The following calls[^]*/s, '') : words)
    .replace(/'([^']*)'/g, '**$1**')
    .replace(/#\{(this|exp|act)\}/g, (_, place) => `**${typeof places[place] === 'string' ? places[place] : (shownInMessages(places[place])?.slice(1, -1) ?? chai.util.objDisplay(places[place]))}**`);
  const prefix = flagOf(assertion, 'message');
  const elements = isJQuery(object) && object.length ? { numElements: object.length, visible: isSeen(object) } : {};
  if (elements.numElements && TELLS_SELECTOR.test(words)) elements.selector = state.current?.args?.[0];
  const said = { name: 'assert', message: prefix ? `${prefix}: ${text}` : text, type: state.said ? 'child' : 'parent', instrument: 'command', event: false, ...elements, ...about, holds };
  if (state.said) state.said.push(said);
  else endAssertion(said);
};
const endAssertion = ({ holds, ...said }) => logged({ ...said, state: holds ? 'passed' : 'failed', ended: true });
/** Ends what was said and logged while a command ran. */
const endInLog = (command, error) => {
  command.said?.forEach(endAssertion);
  command.said = null;
  for (const log of command.logs ?? []) if (log.get('state') === 'pending') error ? log.error(error) : log.end();
};

const logDone = (name, message = '') => isLogHeard() && logged({ name, message, type: 'parent', instrument: 'command', event: false, state: 'passed', ended: true });
/** `Cypress.log()`: what is not said is taken from the command that runs, and with it the entry ends. */
const logForPlugin = ({ groupStart, groupEnd, emitOnly: _, autoEnd = true, ...given } = {}) => {
  const command = state.running.at(-1) ?? state.current;
  const { $el, message = command?.args ?? [] } = given;
  const elements = isJQuery($el) ? { numElements: $el.length, visible: isSeen($el) } : {};
  const isChild = command && command.definition.subject !== false && !command.isFirst;
  const log = logged({ name: command?.name, type: isChild ? 'child' : 'parent', instrument: 'command', event: false, renderProps: () => ({}), consoleProps: () => ({}), ...elements, ...given, message: inLog(message) });
  if (groupStart) groups.push(log);
  if (groupEnd) groups.pop();
  if (autoEnd && command) (command.logs ??= []).push(log);
  return log;
};

let doublesInLog = {};
const forgetLog = () => {
  doublesInLog = {};
  groups = [];
};
const logDouble = (double, kind) => {
  if (!isLogHeard()) return double;
  doublesInLog[kind] = (doublesInLog[kind] ?? 0) + 1;
  const name = `${kind}-${doublesInLog[kind]}`;
  logged({ name, instrument: 'agent' });
  const { invoke } = double;
  double.invoke = function (run, self, given) {
    const alias = double.__alias;
    const called = [kind, undefined].includes(double.displayName) ? 'function' : double.displayName;
    const shown = [...[...given].slice(0, 3).map(shownInCall), ...(given.length > 3 ? ['...'] : [])];
    logged({ name, message: `${alias ?? called}(${shown.join(', ')})`, type: 'parent', instrument: 'command', event: true, ...(alias && { alias: [alias], aliasType: 'agent' }), state: 'passed', ended: true });
    return invoke.call(this, run, self, given);
  };
  return double;
};

/** How many elements a command was about, and whether they are seen. */
const seenBy = ({ name, args, chain, definition, subject }) => {
  if (name === 'wrap') [subject] = args;
  else if (name === 'invoke' || name === 'its') [subject] = chainOf(chain).length > 1 ? [subjectOf(chainOf(chain).slice(0, -1))] : [];
  else if (!definition.isQuery || String(args[0]).startsWith('@')) return {};
  else if (subject === null && name !== 'focused') return { numElements: 0 };
  return isJQuery(subject) ? { numElements: subject.length, visible: isSeen(subject) } : {};
};

/** Tells who listens that a command begins, and answers how to tell its end. */
const logCommand = (command, next) => {
  if (!isLogHeard()) return null;
  const { name, args, definition } = command;
  if (name === 'intercept') {
    const alias = next?.name === 'as' && next.chain === command.chain ? next.args[0] : null;
    logged({ name: 'route', instrument: 'route', ...(alias && { alias, aliasType: 'primitive' }) });
  }
  if (args.some((one) => isOptions(one) && one.log === false) || isAssertion(command)) return null;
  if (!(definition.isOwn || definition.isOverwritten) || UNSAID.includes(name)) {
    const before = failures;
    return {
      passed() {},
      failed(error) {
        // Nobody has said yet what failed.
        if (failures === before) logged({ name, message: inLog(args), type: command.isFirst ? 'parent' : 'child', instrument: 'command', event: false, state: 'failed', ended: true, error, err: error });
      },
    };
  }
  const begun = new Date();
  const about = {
    name, message: messageFor(command), type: typeFor(command), instrument: 'command', event: false, hidden: false, chainerId: command.chain, url: page.window?.location.href ?? '',
    timeout: command.extra.timeout ?? setting('defaultCommandTimeout'), viewportWidth: setting('viewportWidth'), viewportHeight: setting('viewportHeight'), wallClockStartedAt: begun.toJSON(), createdAtTimestamp: begun.getTime(),
    ...(name === 'wait' && typeof args[0] !== 'number' && { aliasType: 'route' }),
    testId: state.test && attributesOf(state.test).id, testCurrentRetry: state.test?.attempt ?? 0, updatedAtTimestamp: begun.getTime(), renderProps: () => ({}), consoleProps: () => ({ name, type: 'command', props: {} }),
  };
  const before = about.type === 'child' && !definition.isQuery && !command.isFirst ? subjectOf(chainOf(command.chain)) : null;
  const elements = isElements(before) ? $(before).toArray() : [];
  const isEach = PRESSES.includes(name) && args.some((one) => isOptions(one) && one.multiple);
  const isSaid = elements.length === 1 || isEach || !PRESSES.includes(name);
  const logs = (isEach ? elements : [elements]).map((one) => logged({ ...about, ...(elements.length && isSaid && { numElements: isEach ? 1 : elements.length, visible: isSeen($(one)) }) }));
  if (name === 'within') groups.push(logs[0]);
  return {
    passed() {
      const seen = seenBy(command);
      for (const log of logs) log.set({ ...seen, state: 'passed', ended: true });
      endGroup(logs[0]);
    },
    failed(error) {
      for (const log of logs) log.error(error);
      endGroup(logs[0]);
    },
  };
};
