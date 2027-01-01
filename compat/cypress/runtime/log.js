// The log of commands, as plugins fill it and hear of it. Nobody sees it here.

let entries = 0;
let failures = 0;
/** The entries that others stand under, the innermost last. */
let groups = [];
const endGroup = (log) => {
  if (groups.includes(log)) groups = groups.slice(0, groups.indexOf(log));
};
const shownWithStack = (error) => String(error.stack ?? error);
/** Where and when an entry is made. */
const surroundings = () => {
  const now = new Date();
  const testId = state.test && attributesOf(state.test).id;
  return {
    alias: undefined, aliasType: undefined, referencesAlias: undefined, err: undefined, event: false, hidden: false, isCrossOriginLog: false, ...(isVersion(15) && { defaultCollapsedState: undefined }),
    chainerId: state.current?.chain, url: page.hasVisited ? (page.address ?? '') : '', timeout: setting('defaultCommandTimeout'), viewportWidth: setting('viewportWidth'), viewportHeight: setting('viewportHeight'),
    testId, hookId: testId, testCurrentRetry: state.test?.attempt ?? 0, wallClockStartedAt: now.toJSON(), createdAtTimestamp: now.getTime(), updatedAtTimestamp: now.getTime(), renderProps: () => ({}),
  };
};
const logged = (options = {}) => {
  const { consoleProps = () => ({}), more = () => ({}), ...given } = options;
  let details = consoleProps;
  const values = {
    id: `log-${location.origin}-${++entries}`, state: 'pending', ...(given.instrument === 'command' && surroundings()), ...(groups.length && { group: groups.at(-1).get('id'), groupLevel: groups.length }), ...given,
    consoleProps: () => ({ name: values.name, type: values.event ? 'event' : 'command', props: details() ?? {}, ...(values.err && { error: shownWithStack(values.err) }), ...more() }),
  };
  /** As listeners get it, where nothing is left to call. */
  const shown = () => ({ ...values, consoleProps: values.consoleProps(), renderProps: values.renderProps?.() ?? {} });
  if (values.state === 'failed') failures++;
  const log = {
    get: (name) => (name ? values[name] : values),
    set(name, value) {
      const { consoleProps: changed, ...others } = typeof name === 'object' ? name : { [name]: value };
      if (changed) details = typeof changed === 'function' ? changed : () => changed;
      Object.assign(values, others);
      tell('log:changed', shown(), log);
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
    toJSON: shown,
    attributes: values,
  };
  tell('log:added', shown(), log);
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

// --- what the page does by itself ---

const LOADING = "This event initially fires when your application fires its 'beforeunload' event and completes when your application fires its 'load' event after the next page loads.";
const logEvent = (name, message, more) => logged({ name, message, type: 'parent', event: true, instrument: 'command', ...more });
/** Commands that lead the page somewhere, which say so themselves. */
const isLedByTest = () => ['visit', 'reload', 'go', 'session'].includes(state.current?.name) && !state.current.isDone;
const pageInLog = {
  loading: null,
  leaves() {
    if (this.loading || isLedByTest() || !isLogHeard()) return;
    this.loading = logEvent('page load', '--waiting for new page to load--', { timeout: setting('pageLoadTimeout'), consoleProps: () => ({ Note: LOADING }) });
  },
  isThere() {
    this.loading?.set({ message: '--page loaded--', state: 'passed', ended: true });
    this.loading = null;
  },
  moves(url, by, given) {
    if (isLedByTest() || !isLogHeard()) return;
    logEvent('new url', url, { url, state: 'passed', ended: true, consoleProps: () => ({ 'New Url': url, 'Url Updated By': by, ...(given && { Args: given }) }) });
  },
  sends(event) {
    if (event.defaultPrevented || !isLogHeard()) return;
    logEvent('form sub', '--submitting form--', { state: 'passed', ended: true, consoleProps: () => ({ 'Originated From': event.target, Args: event }) });
  },
  /** The empty page that a session begins and ends with. */
  clears() {
    if (!isLogHeard()) return;
    const log = logEvent('page load', '--waiting for new page to load--', { timeout: setting('pageLoadTimeout'), consoleProps: () => ({ Note: LOADING }) });
    log.set({ name: 'Clear page', message: '', type: 'system', state: 'passed', ended: true });
  },
};

const asksInLog = {
  isOn: false,
  /** Whether the page may have asked for something that has not been told yet. */
  mayAsk: false,
  known: new Map(),
  /** The interceptions of a request, by the browser's name for it. */
  seen: new Map(),
  answers: new Map(),

  /** What the page has asked for is told before the next command. */
  async catchUp() {
    const isOn = !isBridge && isLogHeard();
    if (isOn === this.isOn && !(isOn && this.mayAsk)) return;
    this.isOn = isOn;
    this.mayAsk = false;
    await call('logRequests', { on: isOn });
  },
  forget() {
    this.known.clear();
    this.seen.clear();
    this.answers.clear();
  },

  sent({ id, isLed, routes, request }) {
    if (!isLogHeard() || !state.test || routes.some((route) => requests.routes.get(route)?.answer?.log === false)) return;
    const { url, method, headers, resourceType } = request;
    const { origin, pathname, search } = new URL(url);
    const about = { url: origin === location.origin ? pathname + search : url, status: null };
    const interceptions = () => this.seen.get(id) ?? [];
    const last = () => interceptions().at(-1);
    const isOurs = () => interceptions().some(({ isAnswered }) => isAnswered);
    const log = logEvent('request', '', {
      displayName: resourceType, url, method, timeout: 0,
      renderProps: () => ({
        indicator: about.status === null ? 'pending' : /^[23]/.test(about.status) ? 'successful' : 'bad',
        interceptions: interceptions().map(({ route }) => ({ command: 'intercept', alias: route.alias ?? undefined, type: route.handler ? 'function' : route.answer ? 'stub' : 'spy' })),
        message: [method, about.status, about.url].filter((one) => one !== null).join(' '),
        status: interceptions().find(({ changed }) => changed)?.changed,
        wentToOrigin: !isOurs(),
      }),
      consoleProps: () => {
        const matched = interceptions().map(({ route, interception: { request, response } }) => ({
          ...(route.alias && { Alias: route.alias }), Request: request, ...(response && { Response: response }), RouteMatcher: route.matcher, RouteHandler: route.handler ?? route.answer,
          'RouteHandler Type': route.handler ? 'Function' : route.answer ? 'StaticResponse stub' : 'Spy',
        }));
        const { request: sent, response } = last()?.interception ?? {};
        return {
          'Resource Type': resourceType, Method: method, URL: url, 'Request went to origin?': isOurs() ? 'no (response was stubbed, see below)' : 'yes', 'Request Headers': headers,
          ...(last()?.changed === 'req modified' && { 'Request modified?': 'yes' }), ...(matched.length > 1 ? { 'Matched `cy.intercept()`s': matched } : matched.length && { 'Matched `cy.intercept()`': matched[0] }), ...(sent?.body && { 'Request Body': sent.body }),
          ...(about.status !== null && { 'Response Status Code': about.status, 'Response Headers': about.headers, ...(response && { 'Response Body': response.body }) }), ...(about.error && { Error: about.error }),
        };
      },
    });
    // Of a request that is led on the first entry gets the answer, as in Cypress.
    if (!isLed || !this.known.has(id)) this.known.set(id, { log, about, last });
  },
  end(id, about, state, more) {
    const known = this.known.get(id);
    if (!known || known.log.get('ended')) return;
    Object.assign(known.about, about);
    const alias = known.last()?.route.alias;
    known.log.set({ state, ended: true, ...(alias && { alias, aliasType: 'route' }), ...more });
  },
  got({ id, status, headers }) {
    // What a route has done is known a little later.
    if (this.seen.get(id)?.every(({ interception }) => interception.state === 'Complete') ?? true) this.end(id, { status, headers }, 'passed');
    else this.answers.set(id, { id, status, headers });
  },
  completed(seen) {
    for (const [id, all] of this.seen) {
      if (!all.some(({ interception }) => seen.includes(interception))) continue;
      for (const { route } of all) route.log?.set('numResponses', route.log.get('numResponses') + 1);
      const answer = this.answers.get(id);
      this.answers.delete(id);
      if (answer) this.got(answer);
    }
  },
  lost({ id, isGivenUp }) {
    const known = this.known.get(id);
    // Before 16 nobody hears of one that the page has given up.
    if (!known || (isGivenUp && !isVersion(16))) return;
    const error = this.seen.get(id)?.some(({ route }) => route.answer?.forceNetworkError) ? new Error('forceNetworkError called')
      : isGivenUp ? named(new Error('The browser closed the connection before the response completed.'), 'BrowserConnectionClosedError') : new Error(`CDP Fetch response failed for ${known.log.get('url')}: Failed`);
    this.end(id, { error }, 'failed', { err: error });
  },
};
const named = (error, name) => Object.assign(error, { name });

const routeInLog = (route, name) => {
  const { matcher, answer, handler } = route;
  const { method = '*', url } = matcher;
  const body = answer?.body;
  route.log = logged({
    name: 'route', instrument: 'route', method, url, status: answer ? (answer.statusCode ?? 200) : undefined, numResponses: 0, isStubbed: Boolean(answer || handler), renderProps: () => ({}),
    response: handler ? '< callback function >' : !answer ? '< passthrough >' : body === undefined ? '< empty body >' : typeof body === 'string' ? body : '< callback function >',
    ...(name && { alias: name, aliasType: 'primitive' }),
    consoleProps: () => ({ Method: method, URL: url, Status: answer ? (answer.statusCode ?? 200) : undefined, 'Route Matcher': matcher, 'Static Response': answer, Alias: name ?? undefined }),
  });
};

/** How many elements a command was about, and whether they are seen. */
const seenBy = ({ name, args, chain, definition, subject }) => {
  if (name === 'wrap') [subject] = args;
  else if (name === 'invoke' || name === 'its') [subject] = chainOf(chain).length > 1 ? [subjectOf(chainOf(chain).slice(0, -1))] : [];
  else if (!definition.isQuery || String(args[0]).startsWith('@')) return {};
  else if (subject === null && name !== 'focused') return { numElements: 0 };
  return isJQuery(subject) ? { numElements: subject.length, visible: isSeen(subject) } : {};
};

/** What plugins read beside the name of a command. */
const detailsOf = (command) => {
  const { name, args, definition, subject, isOver } = command;
  const isFound = isJQuery(subject);
  if (!isOver) return definition.isQuery && name === 'get' ? {} : { Yielded: undefined };
  return {
    ...(definition.isQuery && typeof args[0] === 'string' && isFound && { Selector: args[0] }),
    ...(isFound && { Elements: subject.length }),
    Yielded: isFound ? inConsole(subject) : subject,
  };
};
const inConsole = ($found) => ($found.length === 1 ? $found[0] : $found.toArray());

/** Tells who listens that a command begins, and answers how to tell its end. */
const logCommand = (command, next) => {
  if (!isLogHeard()) return null;
  const { name, args, definition } = command;
  if (name === 'intercept') {
    command.nameInLog = next?.name === 'as' && next.chain === command.chain ? next.args[0] : null;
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
    testId: state.test && attributesOf(state.test).id, testCurrentRetry: state.test?.attempt ?? 0, updatedAtTimestamp: begun.getTime(), renderProps: () => ({}), consoleProps: () => detailsOf(command),
  };
  const before = about.type === 'child' && !definition.isQuery && !command.isFirst ? subjectOf(chainOf(command.chain)) : null;
  const elements = isElements(before) ? $(before).toArray() : [];
  const isEach = PRESSES.includes(name) && args.some((one) => isOptions(one) && one.multiple);
  const isSaid = elements.length === 1 || isEach || !PRESSES.includes(name);
  const logs = (isEach ? elements : [elements]).map((one) => logged({ ...about, ...(elements.length && isSaid && { numElements: isEach ? 1 : elements.length, visible: isSeen($(one)) }) }));
  if (name === 'within' || name === 'session') groups.push(logs[0]);
  if (name === 'session') [command.sessionInLog] = logs;
  return {
    passed() {
      command.isOver = true;
      const seen = seenBy(command);
      for (const log of logs) log.set({ ...seen, state: command.warns ? 'warned' : 'passed', ended: true });
      endGroup(logs[0]);
    },
    failed(error) {
      for (const log of logs) log.error(error);
      endGroup(logs[0]);
    },
  };
};
