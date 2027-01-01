// The log of commands, as plugins fill it and hear of it. Nobody sees it here.

let entries = 0;
let failures = 0;
let lastFailed = null;
/** The entries that others stand under, the innermost last. */
let groups = [];
const endGroup = (log) => {
  if (groups.includes(log)) groups = groups.slice(0, groups.indexOf(log));
};
const placeInLog = () => pageInLog.url || (page.address ?? '');
const shownWithStack = (error) => String(error.stack ?? error);
/** Where and when an entry is made. */
const surroundings = () => {
  const now = new Date();
  const testId = state.test && attributesOf(state.test).id;
  return {
    alias: undefined, aliasType: undefined, referencesAlias: undefined, err: undefined, hidden: false, isCrossOriginLog: false, ...(isVersion(15) && { defaultCollapsedState: 'open' }),
    chainerId: state.current?.chain, url: placeInLog(), timeout: setting('defaultCommandTimeout'), viewportWidth: setting('viewportWidth'), viewportHeight: setting('viewportHeight'),
    testId, hookId: state.hook ? `h${state.hook}` : testId, testCurrentRetry: state.test?.attempt ?? 0, wallClockStartedAt: now.toJSON(), createdAtTimestamp: now.getTime(), updatedAtTimestamp: now.getTime(), renderProps: () => ({}),
  };
};
const logged = (options = {}) => {
  const { consoleProps = () => ({}), more = () => ({}), ...given } = options;
  let details = consoleProps;
  const values = {
    id: `log-${location.origin}-${++entries}`, state: 'pending', ...surroundings(), ...(given.instrument === 'command' ? { event: false } : { message: undefined, timeout: undefined }), ...(groups.length && { group: groups.at(-1).get('id'), groupLevel: groups.length }), ...given,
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
      lastFailed = log;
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

/** What went wrong is said in more words than when its entry was told. */
const sayAgain = (error) => lastFailed?.get('err') === error && lastFailed.set({});

const inLog = (value) => {
  if (isElements(value)) return describeElements(value);
  if (typeof value === 'function') return 'function(){}';
  if (Array.isArray(value)) return value.map((one) => (Array.isArray(one) ? `[${inLog(one)}]` : inLog(one))).join(', ');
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
  if (name === 'session' && wrongInSession(...args)) return inLog(args);
  if (name === 'visit') return String(isOptions(args[0]) ? args[0].url : args[0]);
  if (['readFile', 'writeFile', 'screenshot', 'session'].includes(name)) return args.length && !isOptions(args[0]) ? inLog(args[0]) : '';
  if (name === 'wrap') return inLog(args[0]);
  if (name === 'wait' && Array.isArray(args[0])) return `[${inLog(args[0])}]`;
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

/** Such a text keeps its quotes. */
const isNumeric = (text) => text.trim() !== '' && !Number.isNaN(Number(text));
const TELLS_SELECTOR = / to (exist in the DOM|contain|have a length of|have property) ?/;
/** What `contains` has not found: Cypress before 16 has no name for it. */
const missedBy = ({ args }) => (isVersion(16) ? args.filter((one) => !isOptions(one)).join(', ') : undefined);
/** What is said while a command waits for it can be said many times, and only the last time is told. */
const sayInLog = (assertion, holds, message, { expected, actual, ...about } = {}) => {
  if (!isLogHeard()) return;
  const object = flagOf(assertion, 'object');
  const places = { this: object, exp: expected, act: actual ?? object };
  const words = (typeof message === 'function' ? message() : message) ?? '';
  // Why it did not hold is not said where it does.
  const text = (holds ? words.replace(/,? but\b.*|\n\n {4}The following calls[^]*/s, '') : words)
    .replace(/'([^']*)'/g, (shown, inner) => `**${inner || shown}**`)
    .replace(/#\{(this|exp|act)\}/g, (_, place) => `**${typeof places[place] === 'string' && !isNumeric(places[place]) ? places[place] : (shownInMessages(places[place])?.slice(1, -1) ?? chai.util.objDisplay(places[place]))}**`);
  const prefix = flagOf(assertion, 'message');
  const elements = isJQuery(object) && object.length ? { numElements: object.length, visible: isSeen(object) } : {};
  if (elements.numElements && TELLS_SELECTOR.test(words)) elements.selector = state.current?.args?.[0];
  const isFound = isJQuery(object) && object.length > 0;
  const details = { Message: `${prefix ? `${prefix}: ` : ''}${text.replaceAll('**', '')}`, ...(isFound && { subject: object }), ...((!isFound || expected !== undefined) && { expected, actual: isJQuery(object) ? actual : actual ?? object }) };
  const said = { timeout: 0, consoleProps: () => details, name: 'assert', message: prefix ? `${prefix}: ${text}` : text, type: state.said ? 'child' : 'parent', instrument: 'command', event: false, ...elements, ...about, holds };
  if (state.said) state.said.push(said);
  else endAssertion(said);
};
const endAssertion = ({ holds, rest, ...said }, error) => {
  if (rest) ({ holds } = rest);
  const log = logged({ ...said, ...(!holds && error && { error, err: error }), state: holds ? 'passed' : 'failed', ended: true });
  if (!holds) lastFailed = log;
  // Of several things that are checked at once the first is told, and then the last in its place.
  if (rest) log.set({ message: rest.message, consoleProps: rest.consoleProps });
};
/** Ends what was said and logged while a command ran. */
const endInLog = (command, error) => {
  // A command is not to blame for what is said of what it found.
  command.hasHeld = command.said?.at(-1)?.holds === false;
  command.said?.forEach((said) => endAssertion(said, error));
  command.said = null;
  for (const log of command.logs ?? []) if (log.get('state') === 'pending') error ? log.error(error) : log.end();
};

const logDone = (name, message = '', details = {}) => isLogHeard() && logged({ name, message, consoleProps: () => details, type: 'parent', instrument: 'command', event: false, state: 'passed', ended: true });
/** `Cypress.log()`: what is not said is taken from the command that runs, and with it the entry ends. */
const logForPlugin = ({ groupStart, groupEnd, emitOnly: _, autoEnd = true, ...given } = {}) => {
  const command = state.running.at(-1) ?? state.current;
  const { $el, message = command?.args ?? [] } = given;
  const elements = isJQuery($el) ? { numElements: $el.length, visible: isSeen($el) } : {};
  const isChild = command && command.definition.subject !== false && !command.isFirst;
  const log = logged({ name: command?.name, type: isChild ? 'child' : 'parent', instrument: 'command', event: false, renderProps: () => ({}), consoleProps: () => ({ Yielded: undefined }), ...elements, ...given, message: inLog(message) });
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
const logDouble = (double, kind, owner) => {
  if (!isLogHeard()) return double;
  doublesInLog[kind] = (doublesInLog[kind] ?? 0) + 1;
  const name = `${kind}-${doublesInLog[kind]}`;
  double.inLog = logged({ name, instrument: 'agent', url: placeInLog() });
  const { invoke } = double;
  double.invoke = function (run, self, given) {
    const alias = double.__alias;
    const called = [kind, undefined].includes(double.displayName) ? 'function' : double.displayName;
    const shown = [...[...given].slice(0, 3).map(shownInCall), ...(given.length > 3 ? ['...'] : [])];
    const log = logged({ name, message: `${alias ?? called}(${shown.join(', ')})`, type: 'parent', instrument: 'command', event: true, ...(alias && { alias: [alias], aliasType: 'agent' }), state: 'passed', ended: true,
      consoleProps: () => ({ 'Call #': double.callCount, ...(alias && { Alias: alias }), [`${kind === 'stub' ? 'Stubbed' : 'Spied'} Obj`]: owner, [kind]: double, Context: self, Arguments: [...given], Returned: double.lastCall?.returnValue }),
      more: () => ({ name: `${name} called`, error: null }),
    });
    try {
      return invoke.call(this, run, self, given);
    } finally {
      log.set({});
    }
  };
  return double;
};

// --- what the page does by itself ---

const LOADING = "This event initially fires when your application fires its 'beforeunload' event and completes when your application fires its 'load' event after the next page loads.";
const logEvent = (name, message, more) => logged({ name, message, type: 'parent', event: true, instrument: 'command', ...more });
/** Commands that lead the page somewhere, which say so themselves. */
const isLedByTest = () => ['visit', 'reload', 'go', 'session'].includes(state.current?.name) && !state.current.isDone;
const pageInLog = {
  /** Where the page is, or was before a session took it away. */
  url: '',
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
    // The log hears of these a little later, as when the same script leads the page on.
    if (by === 'pushState' || by === 'replaceState') queueMicrotask(() => this.moved(url, by, given));
    else this.moved(url, by, given);
  },
  moved(url, by, given) {
    this.url = url;
    // Of a step back nothing is told after 13.
    if ((by === 'popstate' && isVersion(14)) || isLedByTest() || !isLogHeard()) return;
    if (by === 'popstate') [by, given] = ['page navigation event (load)'];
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
    pageInLog.url = '';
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
        const matched = interceptions().map(({ route, isAnswered, interception: { request, response } }) => ({
          ...(route.alias && { Alias: route.alias }), Request: lodash.omit(request, requests.called.has(request) ? [] : ['alias']), ...(response && { Response: lodash.omit(response, [...(isAnswered || isVersion(16) ? ['httpVersion'] : []), 'method', ...(isAnswered ? ['statusMessage'] : [])]) }), RouteMatcher: route.matcher, RouteHandler: route.handler ?? route.answer,
          'RouteHandler Type': route.handler ? 'Function' : route.answer ? 'StaticResponse stub' : 'Spy',
        }));
        const { request: sent, response } = last()?.interception ?? {};
        return {
          'Resource Type': resourceType, Method: method, URL: url, 'Request went to origin?': isOurs() ? 'no (response was stubbed, see below)' : 'yes', 'Request Headers': headers,
          ...(last()?.changed === 'req modified' && { 'Request modified?': 'yes' }), ...(last()?.changed === 'res modified' && { 'Response modified?': 'yes' }), ...(matched.length > 1 ? { 'Matched `cy.intercept()`s': matched } : matched.length && { 'Matched `cy.intercept()`': matched[0] }), ...(sent?.body && { 'Request Body': sent.body }),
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
  /** A command has given a request its name. */
  renamed(interception) {
    for (const [id, all] of this.seen) if (all.some((one) => one.interception === interception)) this.known.get(id)?.log.set({});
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
  lost({ id, isGivenUp, why }) {
    const known = this.known.get(id);
    // Before 16 nobody hears of one that the page has given up.
    if (!known || (isGivenUp && !isVersion(16))) return;
    const error = this.seen.get(id)?.some(({ route }) => route.answer?.forceNetworkError) ? new Error('forceNetworkError called')
      : isGivenUp ? named(new Error('The browser closed the connection before the response completed.'), 'BrowserConnectionClosedError') : new Error(why === 'net::ERR_CONNECTION_REFUSED' ? `connect ECONNREFUSED ${new URL(known.log.get('url')).host}` : `CDP Fetch response failed for ${known.log.get('url')}: Failed`);
    this.end(id, { error }, 'failed', { err: error });
  },
};
const named = (error, name) => Object.assign(error, { name });

const routeInLog = (route, name) => {
  const { matcher, answer, handler } = route;
  const { method = '*', url } = matcher;
  const body = answer?.body;
  route.log = logged({
    name: 'route', instrument: 'route', method, url, ...(answer && { status: answer.statusCode ?? 200 }), snapshot: false, numResponses: 0, isStubbed: Boolean(answer || handler), renderProps: () => ({}),
    response: handler ? '< callback function >' : !answer ? '< passthrough >' : body === undefined ? '< empty body >' : typeof body === 'string' ? body : (Array.isArray(body) && String(body)) || '< callback function >',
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
  return isJQuery(subject) ? { $el: subject, numElements: subject.length, visible: isSeen(subject), highlightAttr: 'data-cypress-el', snapshot: false } : {};
};

/** Keeps what a command knows for its entry in the log. */
const tellLater = (command, more) => void (command.left = { ...command.left, ...more });

/** What plugins read beside the name of a command. */
const detailsOf = (command) => {
  const { name, args, chain, definition, isOver, left = {} } = command;
  const options = args.findLast(isOptions);
  const asked = args[0];
  // Before a command is over nothing but what it was given is known.
  const subject = isOver ? command.result : undefined;
  const before = () => subjectOf(chainOf(chain).slice(0, definition.isQuery ? -1 : undefined));
  const from = command.appliedTo ?? null;
  const yields = { Yielded: name === 'wrap' && isOver && !isPromise(asked) ? inConsole(asked) : isOver && !(name === 'contains' && subject === null) ? inConsole(subject) : undefined };
  const pointed = { 'Applied To': from, ...(left.point && { Elements: 1, Coords: { x: left.point.x, y: left.point.y } }) };
  const ownOptions = lodash.omit(options ?? {}, ['log', ...(name === 'type' && isVersion(16) ? ['delay'] : [])]);
  const shownOptions = Object.keys(ownOptions).length ? ownOptions : undefined;
  const isAlias = typeof asked === 'string' && asked.startsWith('@');
  if (PRESSES.includes(name)) return left.point ? { ...pointed, Options: shownOptions, Yielded: undefined } : isOver || command.hasFailed ? { 'Applied To': from } : yields;
  if (name === 'type') return left.point || left.isThere ? { Typed: asked, ...pointed, Options: shownOptions } : {};
  if (name === 'clear' || name === 'check' || name === 'uncheck' || name === 'select') return { ...pointed, Options: shownOptions };
  if (name === 'focus' || name === 'blur') return { 'Applied To': from };
  if (name === 'submit') return { 'Applied To': from, Elements: 1 };
  if (name === 'trigger') return { Yielded: [from].flat(), 'Event options': left.event };
  if (name === 'scrollTo') return { Position: asked, 'Scrolled Element': from ?? '(undefined)' };
  if (name === 'scrollIntoView') return { 'Applied To': from, 'Scrolled Element': from };
  if (name === 'task') return { task: asked, arg: args[1], ...(isOver && yields) };
  if (name === 'exec') return { 'Shell Used': undefined, ...(isOver && yields) };
  if (name === 'log') return { message: asked };
  if (name === 'viewport') return { Width: setting('viewportWidth'), Height: setting('viewportHeight'), ...left.size };
  if (name === 'visit') return left.visit ?? {};
  if (name === 'session') return left.session ?? (command.sessionInLog ? { Yielded: null } : {});
  if (name === 'wait' && left.waited) return { 'Waited For': left.waited, ...yields };
  if (name === 'request') return left.request ?? { Request: [], Yielded: {} };
  if (name === 'writeFile') return isOver ? { Contents: args[1], 'File Path': left.path } : {};
  if (name === 'readFile') return isOver ? { Contents: subject, 'File Path': left.path } : {};
  if (name === 'screenshot') return isOver && left.picture ? left.picture : options ?? {};
  if (/^(set|get|clear)(All)?Cookies?$/.test(name)) {
    if (!isOver && !left.cookies) return {};
    const found = left.cookies === undefined ? subject : left.cookies;
    if (Array.isArray(found)) return found.length ? { Yielded: found, 'Num Cookies': found.length } : {};
    if (found) return { Yielded: found };
    const isOne = name.endsWith('Cookie');
    return { Yielded: 'null', Note: isOne ? `No cookie with the name: '${asked}' was found${name === 'clearCookie' ? ' or removed' : ''}.` : 'No cookies were found or removed.' };
  }
  if (name === 'its') return isOver ? { Property: `.${args.find((one) => !isOptions(one))}`, Subject: before(), ...yields } : yields;
  if (name === 'invoke') {
    const at = args.findIndex((one) => !isOptions(one));
    return isOver ? { Subject: before(), Function: `.${args[at]}()`, 'With Arguments': args.slice(at + 1), ...yields } : yields;
  }
  if (name === 'get' || definition.subject && definition.isQuery) {
    if (!isOver && name === 'get' && subject === undefined && !command.hasFailed) return {};
    if (isAlias) return { Alias: asked, ...(isJQuery(subject) && { Elements: subject.length }), ...yields };
    const Elements = isJQuery(subject) ? subject.length : 0;
    if (name === 'get') return { Selector: asked, ...yields, Elements };
    if (isJQuery(before())) return { Selector: typeof asked === 'string' ? asked : '', 'Applied To': inConsole(before()), ...yields, Elements };
  }
  if (name === 'contains') {
    const words = typeof args[1] === 'string' || isRegExp(args[1]) ? args[1] : asked;
    return { Content: words, 'Applied To': page.document.body, ...yields, Elements: isJQuery(subject) ? subject.length : 0 };
  }
  if (name === 'focused') return isOver && !subject?.length ? { Yielded: '--nothing--', Elements: 0 } : { ...yields, ...(isOver && { Elements: subject.length }) };
  return yields;
};
const inConsole = (value) => (!isJQuery(value) ? value : value.length === 1 ? value[0] : value.length ? value.toArray() : undefined);
const requestedBy = (args) => {
  const [first, second] = args;
  const { url = '', method = 'GET' } = isOptions(first) ? first : args.length > 1 && isMethod(first) ? { url: second, method: first } : { url: first };
  return { method: method.toUpperCase(), url };
};
/** How long a command may take, as its entry says. */
const timeoutFor = ({ name, args, extra }) => {
  const given = args.findLast(isOptions)?.timeout;
  if (given !== undefined) return given;
  if (['visit', 'reload', 'go'].includes(name)) return setting('pageLoadTimeout');
  if (['request', 'screenshot', 'setCookie', 'clearCookie', 'clearCookies', 'clearAllCookies'].includes(name) || (!isVersion(16) && /^get.*Cookies?$/.test(name))) return setting('responseTimeout');
  if (name === 'wait' && typeof args[0] !== 'number') return setting('responseTimeout');
  if (name === 'task' || name === 'exec') return setting(`${name}Timeout`) ?? 60000;
  return extra.timeout ?? setting('defaultCommandTimeout');
};
/** The name that a command gives to what it found, and the one it asks for. */
const aliasFor = ({ name, args, chain, subject }, next) => {
  const kindOf = (value) => (isJQuery(value) ? 'dom' : 'primitive');
  const named = next?.name === 'as' && next.chain === chain && name !== 'intercept' ? { alias: `@${next.args[0]}`, aliasType: kindOf(subject) } : {};
  if (name !== 'get' || !String(args[0]).startsWith('@')) return named;
  const asked = args[0].slice(1);
  const isRoute = [...requests.routes.values()].some(({ alias }) => [asked, asked.replace(/\.(all|\d+)$/, '')].includes(alias));
  return { ...named, referencesAlias: { name: asked }, aliasType: isRoute ? 'intercept' : typeof subject === 'function' ? 'agent' : kindOf(subject) };
};

const TABLED = [...PRESSES, 'type', 'clear'];
const MODIFIERS_SHOWN = { altKey: 'alt', ctrlKey: 'ctrl', metaKey: 'meta', shiftKey: 'shift' };
const modifiersInLog = () => Object.keys(MODIFIERS_SHOWN).filter((name) => keyboard.held[name]).map((name) => MODIFIERS_SHOWN[name]).join(', ') || null;
/** The events that a command has sent, which Cypress shows as tables. */
const tablesOf = ({ name, events }) => {
  const table = {
    ...(events?.mouse.length && { 1: () => ({ name: 'Mouse Events', data: events.mouse }) }),
    ...(name === 'type' && events?.keys.length && { 2: () => ({ name: 'Keyboard Events', data: events.keys.map(({ fired, ...key }) => ({ ...key, 'Events Fired': fired.join(', ') })) }) }),
  };
  return Object.keys(table).length ? { table } : {};
};
/** Sends an event, and keeps it for the log where a command shows its events. Answers whether the browser may act on it. */
const dispatched = (element, event) => {
  const events = state.current?.events;
  if (!events) return element.dispatchEvent(event);
  if (/^(beforeinput|textInput|input|key)/.test(event.type)) events.keys.at(-1)?.fired.push(event.type);
  const isShown = /^(pointer|mouse)(over|move|down|up)$|click$|^contextmenu$/.test(event.type);
  // A click that a key makes is none of the mouse.
  if (!isShown || events.keys.length) return element.dispatchEvent(event);
  let isStopped = null;
  for (const name of ['stopPropagation', 'stopImmediatePropagation']) {
    const own = event[name];
    event[name] = function () {
      isStopped = true;
      return own.call(this);
    };
  }
  const isAllowed = element.dispatchEvent(event);
  events.mouse.push({ 'Event Type': event.type, 'Target Element': element, 'Prevented Default': isAllowed ? null : true, 'Stopped Propagation': isStopped, 'Active Modifiers': modifiersInLog() });
  return isAllowed;
};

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
        if (failures === before) logged({ name, message: inLog(args), type: command.isFirst ? 'parent' : 'child', instrument: 'command', state: 'failed', ended: true, error, err: error, consoleProps: () => ({ 'Applied To': subjectOf(chainOf(command.chain)) }) });
      },
    };
  }
  const isSession = name === 'session' && !wrongInSession(...args);
  const about = {
    name, message: messageFor(command), type: typeFor(command), instrument: 'command', chainerId: command.chain, url: placeInLog(), timeout: timeoutFor(command),
    ...(name === 'wait' && typeof args[0] !== 'number' && { aliasType: 'route' }), ...((name === 'within' || isSession) && { groupStart: true }), consoleProps: () => detailsOf(command),
    ...(name === 'request' && { renderProps: () => command.left?.shown ?? { indicator: 'pending', message: `${requestedBy(args).method} --- ${requestedBy(args).url}` } }),
    ...(isSession && { more: () => command.left?.held ?? {} }), ...(TABLED.includes(name) && { more: () => tablesOf(command) }),
    ...(name === 'log' && args.length > 1 && { more: () => ({ args: args.slice(1) }) }),
  };
  const before = about.type === 'child' && !definition.isQuery && !command.isFirst ? subjectOf(chainOf(command.chain)) : null;
  const elements = isElements(before) ? $(before).toArray() : [];
  if (elements.length) command.appliedTo = inConsole($(before));
  const isEach = PRESSES.includes(name) && args.some((one) => isOptions(one) && one.multiple);
  const isSaid = elements.length === 1 || isEach || !PRESSES.includes(name);
  const logs = (isEach ? elements : [elements]).map((one) => logged({ ...about, ...(elements.length && isSaid && { numElements: isEach ? 1 : elements.length, visible: isSeen($(one)) }) }));
  if (name === 'within' || isSession) groups.push(logs[0]);
  if (isSession) [command.sessionInLog] = logs;
  if (TABLED.includes(name)) command.events = { mouse: [], keys: [] };
  return {
    passed() {
      command.isOver = true;
      command.result = definition.isQuery ? command.found : subjectOf(chainOf(command.chain));
      const seen = seenBy(command);
      const words = command.left?.words;
      for (const log of logs) log.set({ ...seen, ...aliasFor(command, next), ...(words && { message: words }), ...(command.left?.asked && { referencesAlias: command.left.asked }), ...(name === 'visit' && { url: command.left?.address ?? log.get('url') }), state: command.warns ? 'warned' : 'passed', ended: true });
      endGroup(logs[0]);
    },
    failed(error) {
      if (command.hasHeld) return this.passed();
      command.hasFailed = true;
      if (isSession) logs[0].set({ sessionInfo: { ...logs[0].get('sessionInfo'), status: 'failed' }, state: 'failed', ended: true });
      else for (const log of logs) log.error(error);
      endGroup(logs[0]);
    },
  };
};
