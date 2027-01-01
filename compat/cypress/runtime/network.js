// `cy.intercept`, `cy.wait('@name')` and `cy.request`.

const STATIC = ['body', 'fixture', 'statusCode', 'headers', 'forceNetworkError', 'throttleKbps', 'delay', 'delayMs', 'log'];
const isStatic = (value) => value && typeof value === 'object' && Object.keys(value).length > 0 && Object.keys(value).every((key) => STATIC.includes(key));

const checkStatic = (given, command = 'cy.intercept') => {
  const refuse = (why) => stop(`An invalid StaticResponse was supplied to \`${command}()\`. ${why}\n\nYou passed: ${JSON.stringify(given, null, 2)}`);
  const { statusCode, headers, body, fixture, forceNetworkError, delay } = given;
  if (statusCode !== undefined && !(typeof statusCode === 'number' && statusCode >= 100 && statusCode <= 999)) refuse('`statusCode` must be a number between 100 and 999 (inclusive).');
  if (headers !== undefined && (typeof headers !== 'object' || headers === null)) refuse('`headers` must be a map of strings to strings.');
  if (body !== undefined && fixture !== undefined) refuse('`body` and `fixture` cannot both be set, pick one.');
  if (forceNetworkError && (statusCode !== undefined || headers !== undefined || body !== undefined)) refuse('`forceNetworkError`, if passed, must be the only option in the StaticResponse.');
  if (delay !== undefined && !(Number.isFinite(delay) && delay >= 0)) refuse('`delay` must be finite.');
  return given;
};
const toStatic = (given) => (isStatic(given) ? checkStatic(given) : { body: given });

const parsed = (body, headers) => {
  if (typeof body !== 'string' || !body) return body ?? '';
  if (/^\s*[[{"\dtfn-]/.test(body) && !/^text\/(html|plain|css)/.test(headers['content-type'] ?? '')) {
    try {
      return JSON.parse(body);
    } catch {
      // It is text.
    }
  }
  return body;
};
const written = (body) => (isBytes(body) ? { bytes: bufferLibrary.Buffer.from(body).toString('base64') } : { text: typeof body === 'string' ? body : body === undefined || body === null ? '' : JSON.stringify(body) });
const lowered = (headers = {}) => Object.fromEntries(Object.entries(headers).map(([name, value]) => [name.toLowerCase(), value]));
const isHtml = (text) => /^\s*<[a-z!][\s\S]*>/i.test(text);

const requests = {
  routes: new Map(),
  onTheirWay: new Map(),
  waiters: new Set(),
  /** How often a name was waited for. */
  waited: new Map(),
  /** Those that went with the page that sent them. */
  gone: new Set(),
  /** When each was over. */
  endedAt: new WeakMap(),
  /** Requests whose time nobody has chosen. */
  untimed: new WeakSet(),
  count: 0,

  forget() {
    this.routes = new Map();
    this.onTheirWay = new Map();
    this.waiters = new Set();
    this.waited = new Map();
    this.gone = new Set();
    asksInLog.forget();
  },
  wake() {
    for (const wake of this.waiters) wake();
  },
  /** Looks again whenever something happens to a request. Answers whether it came true in time. */
  until(holds, timeout) {
    return new Promise((resolve) => {
      const finish = (isTrue) => {
        this.waiters.delete(look);
        pristine.clearTimeout(timer);
        resolve(isTrue);
      };
      const look = () => holds() && finish(true);
      const timer = pristine.setTimeout(finish, timeout, false);
      this.waiters.add(look);
      look();
    });
  },

  /** A request that some routes are about. The last one added is asked first, after those that said `middleware`. */
  async arrived({ id, networkId, routes: ids, request: raw }) {
    const run = state.run;
    const all = ids.map((one) => this.routes.get(one)).filter((route) => route && !(route.matcher.times <= route.calls.length));
    const asked = [...all.filter(({ matcher }) => matcher.middleware), ...all.filter(({ matcher }) => !matcher.middleware).toReversed()];
    if (!asked.length) return call('goOn', { id });
    const request = requestOf(raw);
    const seen = [];
    const listeners = { 'before:response': [], response: [], 'after:response': [] };
    const inLog = [];
    if (asksInLog.isOn) asksInLog.seen.set(networkId, inLog);
    this.onTheirWay.set(id, { seen, listeners, request, run, networkId, inLog });
    let answer = null;
    try {
      for (const route of asked) {
        const interception = {
          id: `interceptedRequest${++this.count}`, browserRequestId: id, routeId: route.id, request, state: 'Received', requestWaited: false, responseWaited: false, subscriptions: [], setLogFlag: () => {},
        };
        seen.push(interception);
        route.calls.push(interception);
        inLog.push({ route, interception });
        this.wake();
        if (route.answer) answer = route.answer;
        else if (route.handler) answer = await handled(route.handler, request, listeners, route);
        this.wake();
        if (answer) break;
      }
    } catch (error) {
      if (state.run === run) state.interrupt?.(toError(error));
      return call('goOn', { id });
    }
    if (answer || asked.some(({ handler }) => handler)) seen.forEach((one) => (one.state = 'Intercepted'));
    if (answer && !answer.goesOn) return this.answer(id, answer, seen, request);
    if (answer?.onResponse) listeners.response.push(answer.onResponse);
    const changes = changesOf(request, raw);
    if (Object.keys(changes ?? {}).length) inLog.at(-1).changed = 'req modified';
    if ((await call('goOn', { id, changes, wantsResponse: true })) === false) this.left({ id });
  },

  async answer(id, answer, seen, request) {
    for (const one of this.onTheirWay.get(id)?.inLog ?? []) one.isAnswered = true;
    if (answer.delay ?? answer.delayMs) await wait(answer.delay ?? answer.delayMs);
    if (answer.forceNetworkError) {
      await call('fail', { id });
      return this.failed({ id, message: 'forceNetworkError called' });
    }
    const response = await built(answer);
    const { origin } = request.headers;
    response.headers = { 'access-control-allow-origin': origin && origin !== 'null' ? origin : '*', 'access-control-allow-credentials': 'true', ...response.headers };
    if ((await call('answer', { id, status: response.statusCode, headers: response.headers, ...written(response.body), throttleKbps: answer.throttleKbps })) === false) return this.left({ id });
    this.complete(seen, { ...response, body: parsed(typeof response.body === 'string' ? response.body : JSON.stringify(response.body) ?? '', response.headers), url: request.url, method: null, httpVersion: null, statusMessage: null });
  },

  complete(seen, response) {
    this.end(seen, { response, state: 'Complete' });
  },

  end(seen, how) {
    for (const { request } of seen) {
      if (request.responseTimeout !== undefined) continue;
      request.responseTimeout = setting('responseTimeout');
      this.untimed.add(request);
    }
    for (const one of seen) this.endedAt.set(Object.assign(one, how), pristine.now());
    asksInLog.completed(seen);
    this.wake();
  },

  /** What the server said, before the page sees it. */
  async answered({ id, response: raw }) {
    const known = this.onTheirWay.get(id);
    if (!known) return call('goOn', { id });
    const { seen, listeners, request } = known;
    const response = {
      headers: raw.headers, url: request.url, method: request.method, statusCode: raw.status, statusMessage: raw.statusText || STATUS_TEXTS[raw.status] || '', httpVersion: '1.1', body: raw.bytes ? bytesOf(raw.bytes).buffer : parsed(raw.text, raw.headers),
    };
    if (listeners['before:response'].length || listeners.response.length) for (const one of seen) Object.assign(one, { response, state: 'ResponseIntercepted' });
    const before = JSON.stringify([response.headers, response.statusCode, raw.bytes ? null : response.body]);
    let sent = null;
    let options = {};
    const run = state.run;
    const given = Object.assign(Object.create({
      send(...what) {
        sent = replied(what);
      },
      setDelay(delay) {
        options.delay = delay;
        return this;
      },
      setThrottle(throttleKbps) {
        options.throttleKbps = throttleKbps;
        return this;
      },
    }), response);
    try {
      for (const listener of [...listeners['before:response'], ...listeners.response]) {
        await listener(given);
        if (sent) break;
      }
    } catch (error) {
      if (state.run === run) state.interrupt?.(toError(error));
    }
    Object.assign(response, given);
    if (sent) {
      const answer = await built({ ...sent, statusCode: sent.statusCode ?? response.statusCode, headers: { ...response.headers, ...sent.headers } }, sent.body === undefined && !sent.fixture ? response.body : undefined);
      Object.assign(response, answer);
    }
    const isChanged = sent || before !== JSON.stringify([response.headers, response.statusCode, raw.bytes ? null : response.body]);
    if (options.delay ?? sent?.delay) await wait(options.delay ?? sent.delay);
    if (isChanged) known.inLog.at(-1).changed ??= 'res modified';
    let isThere;
    if (isChanged || options.throttleKbps) {
      const { 'content-encoding': _, 'content-length': __, 'transfer-encoding': ___, ...headers } = response.headers;
      isThere = await call('answer', { id, status: response.statusCode, headers, ...(raw.bytes && !sent ? { bytes: raw.bytes } : written(response.body)), throttleKbps: options.throttleKbps });
    } else isThere = await call('goOn', { id });
    if (isThere === false) return this.left({ id });
    this.complete(seen, { ...response, method: null, ...(isVersion(16) && { httpVersion: null }), body: typeof response.body === 'string' ? parsed(response.body, response.headers) : response.body });
    for (const listener of listeners['after:response']) await listener(response);
  },

  failed({ id, message }) {
    const known = this.onTheirWay.get(id);
    if (!known) return;
    this.end(known.seen, { error: new Error(message), state: 'Errored' });
  },

  /** The names that requests got from `cy.wait` and `cy.get`, and not from a function. */
  called: new WeakSet(),
  call(interception, name) {
    const { request } = interception;
    if (request.alias === undefined) {
      this.called.add(Object.assign(request, { alias: name }));
      asksInLog.renamed(interception);
    }
    return interception;
  },
  /** All requests with this name: of the routes that have it, and those that a function has given it. */
  named(name) {
    return [...this.routes.values()].flatMap((route) => route.calls.filter(({ request }) => (this.called.has(request) ? route.alias : (request.alias ?? route.alias)) === name));
  },

  /** The page that sent it was left, or gave it up. */
  left({ id, isUnderWay = false }) {
    const known = this.onTheirWay.get(id);
    if (!known) return;
    const { seen, listeners, run } = known;
    // Before 16 nobody hears of one that only the server still thinks about.
    if (isUnderWay && !isVersion(16)) return;
    for (const one of seen) {
      if (one.state === 'Complete') continue;
      this.gone.add(one);
      one.error = new Error('The browser closed the connection before the response completed.');
      if (one.state !== 'ResponseIntercepted') one.state = 'Errored';
    }
    this.wake();
    if (!listeners.response.length || seen.some(({ response }) => response) || known.isTold || state.run !== run) return;
    known.isTold = true;
    const why = isVersion(15)
      ? 'the connection to the browser closed before a response was received.\n\nThis connection commonly closes when the page navigates, the request is aborted, or the browser, tab, or window closes, including if the browser crashes.'
      : 'a network error occurred while making the request:\n\nError: Socket closed before finished writing response';
    state.interrupt?.(new CypressError(`A callback was provided to intercept the upstream response, but ${why}`));
  },

  /** Lets what is on its way arrive before the page is left, though not for long: Cypress takes this time anyway. */
  arrive() {
    const isOver = (one) => this.gone.has(one) || ['Complete', 'Errored'].includes(one.state);
    return this.until(() => [...this.onTheirWay.values()].every(({ seen }) => seen.every(isOver)), 100);
  },

  /** The next request to a route that nobody has waited for yet, once it is answered. */
  async next(wanted, options, command) {
    if (!wanted.startsWith('@')) stop(`\`cy.wait()\` only accepts aliases for routes.\nThe alias: \`${wanted}\` did not match a route.`);
    const name = wanted.slice(1);
    const plain = name.replace(/\.all$/, '');
    // A function may give the name to a request that is still to come.
    const isKnown = () => state.aliases.has(name) || state.aliases.has(plain);
    if (!isKnown() && [...this.routes.values()].some(({ handler }) => handler)) await this.until(isKnown, options.requestTimeout ?? options.timeout ?? setting('requestTimeout'));
    const alias = state.aliases.get(name) ?? aliasNamed(state.aliases.has(plain) ? plain : name, 'wait');
    if (!alias.route) stop(`\`cy.wait()\` only accepts aliases for routes.\nThe alias: \`${name}\` did not match a route.`);
    const count = (this.waited.get(name) ?? 0) + 1;
    this.waited.set(name, count);
    tellLater(command, { asked: [...(command.left?.asked ?? []), { cardinal: count, name, ordinal: ordinal(count) }] });
    const inTime = async (what, holds, timeout) => {
      if (!(await this.until(holds, timeout))) stop(`Timed out retrying after ${timeout}ms: \`cy.wait()\` timed out waiting \`${timeout}ms\` for the ${ordinal(count)} ${what} to the route: \`${name}\`. No ${what} ever occurred.`);
    };
    let interception;
    // Any that is answered will do, in the order in which they were sent, and not only the one that was taken first.
    const isAnswered = (one) => !one.responseWaited && ['Complete', 'Errored'].includes(one.state) && !(isVersion(16) && this.gone.has(one));
    const take = () => {
      interception = this.named(name).find(({ requestWaited }) => !requestWaited);
      if (interception) interception.requestWaited = true;
      return interception;
    };
    // Another that waits at the same time gets the next one.
    const answered = () => {
      interception = this.named(name).find(isAnswered);
      if (interception) interception.responseWaited = true;
      return interception;
    };
    await inTime('request', take, options.requestTimeout ?? options.timeout ?? setting('requestTimeout'));
    const responseTimeout = this.untimed.has(interception.request) ? undefined : interception.request.responseTimeout;
    await inTime('response', answered, responseTimeout ?? options.responseTimeout ?? options.timeout ?? setting('responseTimeout'));
    // The page has yet to get the answer, and to do something with it.
    const left = this.endedAt.get(interception) + pace() - pristine.now();
    if (left > 0) await wait(left);
    return this.call(interception, plain);
  },
};
const ordinal = (count) => `${count}${count % 100 > 10 && count % 100 < 14 ? 'th' : (['th', 'st', 'nd', 'rd'][count % 10] ?? 'th')}`;

const hearOf = ({ kind, ...given }) => {
  if (kind === 'request') return requests.arrived(given);
  if (kind === 'response') return requests.answered(given);
  if (kind === 'failed') return requests.failed(given);
  if (kind === 'left') return requests.left(given);
  if (kind === 'sent' || kind === 'got' || kind === 'lost') return asksInLog[kind](given);
  if (kind === 'redirected') return void page.redirects.push(`${given.status}: ${given.url}`);
  if (kind === 'led') return page.led?.(given.origin);
  if (kind === 'outside') return page.sendTo(given.url);
  if (kind === 'moved') page.elsewhere = given.origin === location.origin ? null : given.origin;
};

const requestOf = (raw) => {
  const request = { alias: undefined, body: parsed(raw.bytes ? bytesOf(raw.bytes) : raw.text, raw.headers), headers: { ...raw.headers }, ...(!isVersion(16) && { httpVersion: '1.1' }), method: raw.method, query: Object.fromEntries(new URL(raw.url).searchParams), resourceType: raw.resourceType, responseTimeout: undefined, url: raw.url };
  request.asked = JSON.stringify(request.query);
  Object.defineProperty(request, 'asked', { enumerable: false });
  return request;
};
const changesOf = (request, raw) => {
  const first = requestOf(raw);
  const changes = {};
  if (JSON.stringify(request.query) !== request.asked) {
    const url = new URL(request.url);
    url.search = new URLSearchParams(Object.entries(request.query)).toString();
    request.url = url.href;
  }
  if (request.url !== raw.url) changes.url = new URL(request.url, raw.url).href;
  if (request.method !== raw.method) changes.method = request.method;
  if (JSON.stringify(request.headers) !== JSON.stringify(first.headers)) changes.headers = Object.fromEntries(Object.entries(request.headers).filter(([, value]) => isDefined(value)).map(([name, value]) => [name, String(value)]));
  if (JSON.stringify(request.body) !== JSON.stringify(first.body)) Object.assign(changes, written(request.body));
  return Object.keys(changes).length ? changes : undefined;
};

/** `reply(body)`, `reply(status, body, headers)` and `reply(response)`. */
const replied = (given) => {
  const [first, second, third] = given;
  if (typeof first === 'number') return checkStatic({ statusCode: first, ...(second !== undefined && { body: second }), ...(third && { headers: third }) }, 'req.reply');
  if (given.length > 1) return checkStatic({ body: first, headers: second }, 'req.reply');
  return first === undefined ? {} : isStatic(first) ? checkStatic(first, 'req.reply') : { body: first };
};

/** Lets a function of the test decide about a request. */
const handled = async (handler, request, listeners, route) => {
  let answer = null;
  const tools = {
    reply(...given) {
      if (typeof given[0] === 'function') return this.continue(given[0]);
      if (answer) stop('`req.reply()` and/or `req.continue()` were called to signal request completion multiple times, but a request can only be completed once.');
      answer = replied(given);
    },
    continue(onResponse) {
      if (answer) stop('`req.reply()` and/or `req.continue()` were called to signal request completion multiple times, but a request can only be completed once.');
      answer = { goesOn: true, onResponse };
    },
    redirect(location, statusCode = 302) {
      this.reply({ headers: { location }, statusCode });
    },
    destroy() {
      answer = { forceNetworkError: true };
    },
    on(event, listener) {
      if (!listeners[event]) stop(`\`req.on()\` was called with an unknown event: \`${event}\``);
      listeners[event].push(listener);
      return this;
    },
  };
  const given = Object.setPrototypeOf(request, tools);
  const result = handler(given);
  if (isPromise(result)) await result;
  Object.setPrototypeOf(request, Object.prototype);
  if (request.alias) {
    const known = state.aliases.get(request.alias);
    if (!known?.route) state.aliases.set(request.alias, { chain: [null], route });
  }
  return answer;
};

/** A response as it goes over the line. */
const built = async (answer, otherwise) => {
  const headers = lowered(answer.headers);
  let body = answer.body ?? otherwise;
  let type = null;
  if (answer.fixture !== undefined) {
    const [path, encoding] = String(answer.fixture).split(',').map((one) => one.trim());
    body = await loadFixture(path, encoding ?? (/\.(png|jpe?g|gif|tiff?|zip)$/i.test(path) ? null : undefined));
    type = typeByName(path) || null;
  } else if (typeof body === 'string') type = isHtml(body) ? 'text/html' : null;
  else if (isDefined(body) && !isBytes(body)) type = 'application/json';
  if (type && !headers['content-type']) headers['content-type'] = type;
  const text = body === undefined || body === null ? (body === null ? 'null' : '') : isBytes(body) || typeof body === 'string' ? body : JSON.stringify(body);
  const statusCode = answer.statusCode ?? 200;
  return { statusCode, statusMessage: STATUS_TEXTS[statusCode] ?? '', headers, body: text };
};

const sendable = (matcher) =>
  Object.fromEntries(
    Object.entries(matcher).map(([name, value]) => [
      name,
      isRegExp(value) ? { source: value.source, flags: value.flags.replace('g', '') } : value && typeof value === 'object' && !Array.isArray(value) ? sendable(value) : value,
    ]),
  );
const METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS', 'TRACE', 'COPY', 'LOCK', 'MKCOL', 'MOVE', 'PURGE', 'PROPFIND', 'PROPPATCH', 'UNLOCK', 'REPORT', 'MKACTIVITY', 'CHECKOUT', 'MERGE', 'M-SEARCH', 'NOTIFY', 'SUBSCRIBE', 'UNSUBSCRIBE', 'SEARCH', 'CONNECT'];
const isMethod = (value) => typeof value === 'string' && METHODS.includes(value.toUpperCase());

parent('intercept', async function (...given) {
  if (isBridge) stop('`cy.intercept()` use is not supported in the `cy.origin()` callback. Consider using it outside of the callback instead. Otherwise, please 👍 the following issue and leave a comment with your use-case:');
  this.limit = Infinity;
  let matcher;
  let handler;
  const isText = (value) => typeof value === 'string' || isRegExp(value);
  if (isMethod(given[0]) && isText(given[1])) [matcher, handler] = [{ method: given[0], url: given[1] }, given[2]];
  else if (isText(given[0]) && given.length > 2) [matcher, handler] = [{ url: given[0], ...given[1] }, given[2]];
  else if (isText(given[0])) [matcher, handler] = [{ url: given[0] }, given[1]];
  else if (given[0] && typeof given[0] === 'object') [matcher, handler] = [{ ...given[0], ...(given[0].matchUrlAgainstPath && given[0].url && { path: given[0].url, url: undefined }) }, given[1]];
  else stop('An invalid RouteMatcher was supplied to `cy.intercept()`. The RouteMatcher does not contain any keys. You must pass something to match on.');
  const unknown = Object.keys(matcher).find((key) => !['auth', 'headers', 'hostname', 'https', 'method', 'middleware', 'path', 'pathname', 'port', 'query', 'resourceType', 'times', 'url', 'matchUrlAgainstPath'].includes(key));
  if (unknown) stop(`An invalid RouteMatcher was supplied to \`cy.intercept()\`. Unknown \`RouteMatcher\` properties: \`${unknown}\``);
  const route = { id: `${++requests.count}-route`, matcher, calls: [], alias: null };
  if (typeof handler === 'function') route.handler = handler;
  else if (handler !== undefined) route.answer = toStatic(handler);
  requests.routes.set(route.id, route);
  this.route = route;
  if (isLogHeard()) routeInLog(route, this.nameInLog);
  const { times: _, middleware: __, matchUrlAgainstPath: ___, ...about } = matcher;
  await call('routes', { id: route.id, matcher: sendable(about) });
  this.keeps = null;
});

// --- asking directly ---

const shownHeaders = (headers) => JSON.stringify(headers, null, 2);
const LINE = '-----------------------------------------------------------';
/** What the log tells of an answer. */
const answeredInLog = (response, method, target) => {
  const { allRequestResponses: all = [], status, body, headers, duration } = response;
  const own = target.origin === baseOf()?.replace(/\/$/, '') || target.origin === location.origin ? target.pathname + target.search : target.href;
  return {
    request: { Request: all.length > 1 ? all : all[0] ?? [], Yielded: { body, status, headers, duration } },
    shown: { indicator: /^2/.test(status) ? 'successful' : 'bad', message: `${method} ${status} ${own}` },
  };
};
parent('request', async function (...given) {
  this.limit = Infinity;
  let options;
  if (given[0] && typeof given[0] === 'object') options = { ...given[0] };
  else if (given.length === 1) options = { url: given[0] };
  else if (isMethod(given[0]) && given.length >= 2) options = { method: given[0], url: given[1], body: given[2] };
  else options = { url: given[0], body: given[1] };
  if (!options.url) stop('`cy.request()` requires a `url`. You did not provide a `url`.');
  if (typeof options.url !== 'string') stop('`cy.request()` requires the `url` to be a string.');
  if (options.method !== undefined && !isMethod(options.method)) stop(`\`cy.request()\` was called with an invalid method: \`${options.method}\`. Method can be: \`GET\`, \`POST\`, \`PUT\`, \`DELETE\`, \`PATCH\`, \`HEAD\`, \`OPTIONS\`, or any other method supported by Node's HTTP parser.`);
  let target;
  const at = page.hasVisited ? page.window.location.origin : null;
  try {
    target = /^[a-z][a-z\d+.-]*:\/\//i.test(options.url) ? new URL(options.url) : /^(localhost|www\.)/.test(options.url) ? new URL(`http://${options.url}`) : baseOf() ? joined(options.url) : new URL(options.url, at ?? undefined);
  } catch {
    stop('`cy.request()` must be provided a fully qualified `url` - one that begins with `http`. By default `cy.request()` will use either the current window\'s origin or the `baseUrl` in `cypress.config.js`. Neither of those values were present.');
  }
  // As in Cypress a space becomes %20 here.
  const query = Object.entries(options.qs ?? {}).flatMap(([name, value]) => [value].flat().map((one) => `${encodeURIComponent(Array.isArray(value) ? `${name}[]` : name)}=${encodeURIComponent(one)}`));
  if (query.length) target.search = `${target.search ? `${target.search}&` : '?'}${query.join('&')}`;
  const { body, form = false, headers = {}, auth, failOnStatusCode = true, followRedirect = true, gzip = true, encoding = 'utf8', timeout = setting('responseTimeout'), retryOnNetworkFailure = true, retryOnStatusCodeFailure = false } = options;
  const isForm = Object.prototype.toString.call(body) === '[object FormData]';
  const method = (options.method ?? 'GET').toUpperCase();
  const sent = isForm ? await formBytes(body) : body === undefined || body === null ? {} : form && typeof body === 'object' ? { text: Object.entries(body).map(([name, value]) => `${encodeURIComponent(name)}=${encodeURIComponent(value)}`).join('&'), type: 'application/x-www-form-urlencoded' } : typeof body === 'string' || isBytes(body) ? { ...written(body), ...(form && { type: 'application/x-www-form-urlencoded' }) } : { text: JSON.stringify(body), type: 'application/json' };
  const response = await call('request', { url: target.href, method, headers, body: sent, auth, followRedirect, gzip, encoding, timeout, retryOnNetworkFailure, retryOnStatusCodeFailure });
  const about = `The request we sent was:\n\nMethod: ${method}\nURL: ${target.href}`;
  if (response.late) stop(`\`cy.request()\` timed out waiting \`${timeout}ms\` for a response from your server.\n\n${about}\n\nNo response was received within the timeout.`);
  if (response.problem) {
    stop(`\`cy.request()\` failed trying to load:\n\n${target.href}\n\nWe attempted to make an http request to this URL but the request failed without a response.\n\nWe received this error at the network level:\n\n  > ${response.problem}\n\n${LINE}\n\n${about}\n\n${LINE}\n\nCommon situations why this would fail:\n  - you don't have internet access\n  - you forgot to run / boot your web server\n  - your web server isn't accessible\n  - you have weird network configuration settings on your computer`);
  }
  tellLater(this, answeredInLog(response, method, target));
  if (failOnStatusCode && !response.isOkStatusCode) {
    stop(`\`cy.request()\` failed on:\n\n${target.href}\n\nThe response we received from your web server was:\n\n  > ${response.status}: ${response.statusText}\n\nThis was considered a failure because the status code was not \`2xx\` or \`3xx\`.\n\nIf you do not want status codes to cause failures pass the option: \`failOnStatusCode: false\`\n\n${LINE}\n\n${about}\nHeaders: ${shownHeaders(response.requestHeaders)}\n${sent.text ? `Body: ${sent.text}\n` : ''}\n${LINE}\n\nThe response we got was:\n\nStatus: ${response.status} - ${response.statusText}\nHeaders: ${shownHeaders(response.headers)}\nBody: ${typeof response.body === 'string' ? response.body : JSON.stringify(response.body, null, 2)}\n`);
  }
  if (response.bytes) {
    response.body = bytesOf(response.bytes).buffer;
    delete response.bytes;
    tellLater(this, answeredInLog(response, method, target));
  }
  this.keeps = response;
});
const formBytes = async (form) => {
  const response = new Response(form);
  return { bytes: bufferLibrary.Buffer.from(await response.arrayBuffer()).toString('base64'), type: response.headers.get('content-type') };
};
