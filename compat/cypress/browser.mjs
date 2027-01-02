// The tab in which a file's tests run: it is spoken to in the browser's own protocol.
import { mkdirSync, existsSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { runInNewContext } from 'node:vm';
import { matching } from './assemble.mjs';
import { Cookies, COOKIES_IN_PAGE } from './cookies.mjs';
import { fileFor, whyNot } from './node.mjs';

const PLUGIN = 'chromium';
/** Our own scripts have addresses here, at the origin of the application. */
const OWN = '/__everytest/';

const scope = {};
runInNewContext(matching(), { window: scope, URL, atob });
const { matchesRequest } = scope;

// The application tells who may look into it that it begins: the page around it, or a frame of its own origin next to it.
const BEGIN = `if (window !== window.top) {
  let outermost = window;
  while (outermost.parent !== window.top) outermost = outermost.parent;
  Object.defineProperties(window, { __everytest_top: { value: outermost }, __everytest_parent: { value: window === outermost ? window : window.parent } });
  try { window.frameElement?.__everytest_begin?.(window); } catch {}
  if (window === outermost) Object.defineProperty(window, 'frameElement', { value: null, configurable: true });
  if (window.parent === window.top) for (let index = 0; index < window.top.length; index++) { try { window.top[index].__everytest_begin_here?.(window); } catch {} }
}`;
/** Reads and changes what an origin has stored, for the tests of another one. */
const STORAGE = `<!doctype html><script>
  const stores = { local: localStorage, session: sessionStorage };
  addEventListener('message', ({ data: { everytest }, source }) => {
    if (source !== parent || !everytest) return;
    const { id, clear, write } = everytest;
    for (const [name, store] of Object.entries(stores)) {
      if (clear === true || clear === name) store.clear();
      for (const [key, value] of Object.entries(write?.[name] ?? {})) store.setItem(key, value);
    }
    parent.postMessage({ everytest: { kind: 'done', id, local: { ...localStorage }, session: { ...sessionStorage } } }, '*');
  });
  parent.postMessage({ everytest: { kind: 'ready' } }, '*');
</script>`;
const lowered = (headers) => Object.fromEntries(Object.entries(headers).map(([name, value]) => [name.toLowerCase(), value]));
const listed = (headers) => Object.entries(headers).flatMap(([name, value]) => [value].flat().map((one) => ({ name, value: String(one) })));
/** Headers about where a page may be shown and what may run in it, which would also be against us, and those that are done with once a response was read. */
const RULES = /^(x-frame-options|content-security-policy(-report-only)?)$/i;
const READ = /^(set-cookie|content-encoding|content-length|transfer-encoding)$/i;

const WHOLE = '(?:window|globalThis)';
const member = (names) => `\\s*(?:\\.\\s*${names}\\b|\\[\\s*["']${names}["']\\s*\\])`;
const OUTER = `(?<![\\w$.])(?:${WHOLE}${member('(?:top|parent)')}|top\\b)`;
const OWN_WINDOW = `(?<![\\w$.])(?:${WHOLE}${member('(?:self|window)')}|(?:self|window)\\b(?!\\s*[.[(]))`;
const LEAVES = new RegExp(`${OUTER}(?=${member('location')}|\\s*[!=]==?\\s*${OWN_WINDOW})|(?=[wgt])(?<=${OWN_WINDOW}\\s*[!=]==?\\s*)${OUTER}`, 'g');
/** A page or script that takes itself for the outermost one also where it looks for frames around it. Its bytes stay as they are otherwise. */
export const settledText = (text) => text.replace(LEAVES, (outer) => (outer.includes('parent') ? '__everytest_parent' : '__everytest_top'));
const settled = (bytes) => {
  const text = bytes.toString('latin1');
  const changed = settledText(text);
  return changed === text ? null : Buffer.from(changed, 'latin1');
};
const isText = (type = '') => !type || /text|json|xml|javascript|urlencoded|svg|graphql/.test(type);

/**
 * Frames of other origins stay in the process of the page around them, where the protocol sees what they do. That page comes from
 * no server, so the browser would not let it open one of this machine.
 */
const ONE_PROCESS = ['--disable-site-isolation-trials', '--disable-features=IsolateOrigins,site-per-process,LocalNetworkAccessChecks'];

export class Tab {
  #connection;
  #session;
  #cdp;
  #heard;
  #assets = new Map();
  #routes = new Map();
  /** Requests whose response the page wants to see, with the response once it is there. */
  #watched = new Map();
  /** Whether scripts are read too, as one of them wants to get out of our frame. */
  #settles = false;
  /** The frame that our own page is in. */
  #main = null;
  #visit = null;
  #pending = Promise.resolve();
  /** The folder that stands in for a server, and the origin it is at. */
  #files = null;
  #cookies = new Cookies((method, params) => this.send(method, params));
  /** Headers of requests that wait, when they are not as the browser wrote them. */
  #headers = new Map();
  /** Method and body of a visit that is on its way. */
  #changes = new Map();
  /** Visits by their network id, as a server may send them on. */
  #visits = new Map();
  /** The requests that a test hears of, by the name the network has for them. */
  #heardOf = new Map();
  #isAway = false;
  /** The address of our own page, and that of the application. */
  #own = null;
  #at = null;
  /** Is told why our own page is gone. */
  lost = null;
  /** Where the application was, by origin. */
  #origins = new Set();

  /** `heard` is told what the page says. */
  static async open(connection, config, heard) {
    const tab = new Tab();
    tab.#connection = connection;
    tab.#heard = heard;
    tab.config = config;
    const settings = { viewport: { width: config.viewportWidth, height: config.viewportHeight } };
    // Without it a page may read frames and answers of other origins.
    const args = [...ONE_PROCESS, ...(config.chromeWebSecurity === false ? ['--disable-web-security'] : [])];
    tab.#session = await connection.request(PLUGIN, 'open', { params: { isolate: true, settings, launch: { args, headed: config.headed, ignored: ['--hide-scrollbars'] } } });
    connection.listen(PLUGIN, tab.#session, (event, data) => {
      if (event === 'cdp') tab.#event(data.data ?? data);
    });
    try {
      await tab.#begin();
    } catch (error) {
      // Only a page knows all calls, so it matters what the browser had opened.
      const about = await Promise.race([tab.send('Target.getTargetInfo').catch(() => null), new Promise((done) => setTimeout(done, 1000))]);
      const { type, url } = about?.targetInfo ?? {};
      await tab.close().catch(() => {});
      throw new Error(`${error.message.trim()} (${type ? `the browser had opened a ${type} at ${url || 'no address'}` : 'the browser did not tell what it had opened'})`);
    }
    return tab;
  }

  async #begin() {
    const { config } = this;
    this.#cdp = await this.#call('cdp_attach', {});
    const { userAgent, product } = await this.send('Browser.getVersion');
    this.userAgent = config.userAgent ?? userAgent;
    this.version = product.split('/').at(-1);
    await Promise.all([
      this.send('Page.enable'),
      this.send('Runtime.enable'),
      this.send('Runtime.addBinding', { name: '__everytest_send' }),
      this.send('Page.addScriptToEvaluateOnNewDocument', { source: BEGIN + COOKIES_IN_PAGE }),
      this.send('Emulation.setFocusEmulationEnabled', { enabled: true }),
      this.send('Security.setIgnoreCertificateErrors', { ignore: true }),
      this.send('Page.setDownloadBehavior', { behavior: 'allow', downloadPath: config.downloadsFolder }),
      this.resize(config.viewportWidth, config.viewportHeight),
      config.userAgent && this.send('Emulation.setUserAgentOverride', { userAgent: config.userAgent }),
      // Bodies are read elsewhere, so the browser need not keep them for us.
      this.send('Network.enable', { maxTotalBufferSize: 0, maxResourceBufferSize: 0 }),
      config.blockHosts && this.send('Network.setBlockedURLs', { urls: [config.blockHosts].flat().map((host) => `*://${host}/*`) }),
      this.#listen(),
    ]);
  }

  #call(action, params) {
    return this.#connection.request(PLUGIN, 'call', { session: this.#session, action, params: { timeout: 60000, ...params } });
  }
  send(method, params = {}) {
    return this.#call('cdp_send', { session: this.#cdp, method, params });
  }
  /** What the page reports with `sendBeacon` and has not arrived yet. */
  #reports = new Set();
  #reported = () => {};
  async close() {
    // A page that is closed takes along what it has just sent, as when the component of the last test goes.
    if (this.#reports.size) await Promise.race([new Promise((resolve) => (this.#reported = resolve)), new Promise((done) => setTimeout(done, 500))]);
    this.#connection.unlisten(PLUGIN, this.#session);
    await this.#connection.request(PLUGIN, 'close', { session: this.#session });
  }

  serve(files) {
    this.#files = files;
    return this.#listen();
  }

  resize(width, height) {
    if (width <= (this.width ?? 0) && height <= (this.height ?? 0)) return null;
    [this.width, this.height] = [Math.max(width, this.width ?? 0), Math.max(height, this.height ?? 0)];
    return this.send('Emulation.setDeviceMetricsOverride', { width: this.width, height: this.height, deviceScaleFactor: 1, mobile: false });
  }

  /** Opens our own page at an origin, with these scripts. */
  async show(origin, scripts, given) {
    this.#assets = new Map([...scripts, ['given.js', `window.__everytest_given = ${JSON.stringify(given)};`]]);
    const page = `<!doctype html><meta charset="utf-8"><style>html,body{margin:0;overflow:hidden}iframe{position:absolute;left:0;top:0;border:0;background:#fff}</style><body>${['given.js', ...scripts.keys()].map((name) => `<script src="${OWN}${name}"></script>`).join('')}`;
    this.#assets.set('run', page);
    this.#assets.set('bridge', `<!doctype html><meta charset="utf-8"><body><script src="${OWN}given.js"></script><script src="${OWN}runtime.js"></script>`);
    this.#assets.set('storage', STORAGE);
    this.#cookies.begin(origin);
    const loaded = this.#loaded;
    this.#own = `${origin}${OWN}run`;
    const { errorText, frameId } = await this.send('Page.navigate', { url: this.#own });
    this.#main = frameId;
    if (errorText) throw new Error(`cannot open a page at ${origin}: ${errorText}`);
    await loaded;
  }
  #arrive;
  #loaded = new Promise((resolve) => (this.#arrive = resolve));

  add(name, script) {
    this.#assets.set(name, script);
  }

  async evaluate(expression) {
    const { result, exceptionDetails } = await this.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  }
  /** Tells the page something, in the order in which it is told: the frame in this context, or else the page itself. */
  #told = Promise.resolve();
  #next = null;
  /** Calls may overtake each other on their way, so one goes at a time, with all that has come meanwhile: an answer never comes before its request. */
  tell(message, contextId) {
    if (!this.#next || this.#next.contextId !== contextId) {
      const next = (this.#next = { contextId, messages: [] });
      this.#told = this.#told.then(() => {
        if (this.#next === next) this.#next = null;
        const expression = `for (const text of ${JSON.stringify(next.messages)}) try { __everytest_receive(text); } catch {}`;
        return this.send('Runtime.evaluate', { expression, ...(contextId && { contextId }) });
      }).catch(() => {});
    }
    this.#next.messages.push(JSON.stringify(message));
    return this.#told;
  }

  #event({ method, params }) {
    this.#cookies.event(method, params);
    if (method === 'Page.frameNavigated' && !params.frame.parentId && /^https?:/.test(this.#own ?? '') && params.frame.url !== this.#own) this.lost?.('the application has left it');
    else if (method === 'Inspector.targetCrashed') this.lost?.('it has crashed');
    if (this.#logs) this.#logged(method, params);
    if (method === 'Network.requestWillBeSent' && ['XHR', 'Fetch'].includes(params.type)) this.#kind(params.requestId).resolve(params.type.toLowerCase());
    else if (method === 'Network.requestWillBeSent' && params.type === 'Ping') this.#reports.add(params.requestId);
    else if (method === 'Network.loadingFinished' || method === 'Network.loadingFailed') {
      this.#kinds.delete(params.requestId);
      if (this.#reports.delete(params.requestId) && !this.#reports.size) this.#reported();
    }
    if (method === 'Runtime.bindingCalled' && params.name === '__everytest_send') this.#heard(JSON.parse(params.payload), params.executionContextId);
    else if (method === 'Network.loadingFailed' && params.canceled && this.#heardOf.has(params.requestId)) this.tell({ news: { kind: 'left', id: this.#heardOf.get(params.requestId), isUnderWay: true } });
    else if (method === 'Page.frameNavigated' && params.frame.name === 'everytest-page' && /^https?:/.test(params.frame.url)) {
      const { origin } = new URL(params.frame.url);
      this.#at = params.frame.url;
      this.#origins.add(origin);
      this.tell({ news: { kind: 'moved', origin } });
      if (this.#isAway && !this.#cookies.isAway) {
        this.#isAway = false;
        this.#pending = this.#pending.then(() => this.#listen());
      }
    }
    else if (method === 'Page.loadEventFired') {
      this.#arrive();
      this.#loaded = new Promise((resolve) => (this.#arrive = resolve));
    } else if (method === 'Fetch.requestPaused') {
      this.#paused(params).catch(() => {
        // The page has moved on, and its requests with it.
      });
    }
  }

  // --- requests ---

  #listen() {
    const patterns = [{ urlPattern: `*${OWN}*` }, { urlPattern: '*', resourceType: 'Document' }, { urlPattern: '*', resourceType: 'Document', requestStage: 'Response' }];
    if (this.#routes.size || this.#files || this.#isAway) patterns.push({ urlPattern: '*' });
    if (this.#isAway) patterns.push({ urlPattern: '*', requestStage: 'Response' });
    else if (this.#settles) patterns.push({ urlPattern: '*', resourceType: 'Script', requestStage: 'Response' });
    return this.send('Fetch.enable', { patterns });
  }

  async #paused(params) {
    const { requestId, request, resourceType, responseStatusCode, responseErrorReason, responseHeaders } = params;
    const url = new URL(request.url);
    if (responseStatusCode !== undefined || responseErrorReason) {
      if (!responseErrorReason) await this.#cookies.keep(params);
      const visit = this.#visits.get(params.networkId);
      if (visit && !(responseStatusCode >= 300 && responseStatusCode < 400)) {
        this.#visits.delete(params.networkId);
        if (visit.isFirst && !responseErrorReason && url.origin !== new URL(this.#own).origin) {
          this.#watched.delete(requestId);
          await this.tell({ news: { kind: 'led', origin: url.origin } });
          return this.send('Fetch.failRequest', { requestId, errorReason: 'Aborted' });
        }
      }
      if (this.#watched.has(requestId)) return this.#answered(params);
      if (responseErrorReason) return this.send('Fetch.failRequest', { requestId, errorReason: responseErrorReason });
      return this.#show(params);
    }
    if (url.pathname.startsWith(OWN)) {
      const name = url.pathname.slice(OWN.length);
      const text = name === 'cookies' ? await this.#cookies.asked(url.searchParams) : this.#assets.get(name);
      const type = { run: 'text/html', bridge: 'text/html', storage: 'text/html', cookies: 'text/plain' }[name] ?? 'text/javascript';
      return this.send('Fetch.fulfillRequest', { requestId, responseCode: text === undefined ? 404 : 200, responseHeaders: listed({ 'content-type': `${type}; charset=utf-8`, 'cache-control': 'no-store' }), body: Buffer.from(text ?? '').toString('base64') });
    }
    if (resourceType === 'Document' && params.frameId === this.#main && request.method === 'GET') return this.#lead(requestId, url);
    if (!this.#isAway && this.#cookies.isElsewhere(url) && this.#cookies.isJourney(params)) {
      this.#isAway = true;
      await this.#listen();
    }
    const headers = lowered(request.headers);
    const visit = this.#cookies.isJourney(params) ? this.#visit : null;
    if (visit) {
      this.#visit = null;
      Object.assign(headers, visit.headers);
      this.#headers.set(requestId, headers);
      this.#changes.set(requestId, visit);
      this.#visits.set(params.networkId, { headers: visit.headers, host: url.host, isFirst: visit.isFirst });
    } else if (this.#visits.has(params.networkId)) {
      const { headers: { authorization, 'content-type': _, ...kept }, host } = this.#visits.get(params.networkId);
      Object.assign(headers, kept, authorization && host === url.host && { authorization });
      this.#headers.set(requestId, headers);
    }
    const cookie = await this.#cookies.header(params);
    // A redirect takes along what we wrote for the request before it.
    if (cookie !== undefined || 'cookie' in headers) {
      delete headers.cookie;
      if (cookie) headers.cookie = cookie;
      this.#headers.set(requestId, headers);
    }
    const about = { url: request.url.split('#')[0], method: visit?.method ?? request.method, headers, resourceType: resourceType === 'XHR' && this.#routes.size ? await this.#kindOf(params.networkId) : resourceType.toLowerCase() };
    const asks = headers['access-control-request-method'];
    if (request.method === 'OPTIONS' && asks && [...this.#routes.values()].some((matcher) => matchesRequest(matcher, { ...about, method: asks }))) {
      // What is answered by a test has to be allowed as well.
      return this.send('Fetch.fulfillRequest', { requestId, responseCode: 204, responseHeaders: listed({ 'access-control-allow-origin': headers.origin ?? '*', 'access-control-allow-credentials': 'true', 'access-control-allow-methods': asks, 'access-control-allow-headers': headers['access-control-request-headers'] ?? '*' }) });
    }
    const routes = [...this.#routes].filter(([, matcher]) => matchesRequest(matcher, about)).map(([id]) => id);
    if (routes.length) {
      const bytes = Buffer.concat((request.postDataEntries ?? []).map((entry) => Buffer.from(entry.bytes ?? '', 'base64')));
      const body = visit?.text !== undefined ? { text: visit.text } : isText(headers['content-type']) ? { text: bytes.toString() } : { bytes: bytes.toString('base64') };
      this.#heardOf.set(params.networkId, requestId);
      return this.tell({ news: { kind: 'request', id: requestId, networkId: params.networkId, routes, request: { ...about, ...body } } });
    }
    return this.#pass(requestId, request);
  }

  /** The application wanted to take our place: its frame goes there instead. */
  async #lead(requestId, url) {
    await this.send('Fetch.fulfillRequest', { requestId, responseCode: 204 });
    if (url.href === this.#at) {
      if (this.#settles) return this.lost?.('the application does not stay in a frame');
      this.#settles = true;
      await this.#listen();
    }
    return this.tell({ news: { kind: 'outside', url: url.href } });
  }

  /** Gives the page what the server said, without what would keep it from being shown here. */
  async #show({ requestId, resourceType, responseStatusCode, responseHeaders }) {
    const goOn = () => this.send('Fetch.continueRequest', { requestId });
    const isPage = resourceType === 'Document';
    if ((!isPage && !(this.#settles && resourceType === 'Script')) || responseStatusCode < 200 || [204, 205, 304].includes(responseStatusCode) || (responseStatusCode >= 300 && responseStatusCode < 400)) return goOn();
    const type = responseHeaders.find(({ name }) => /^content-type$/i.test(name))?.value ?? '';
    const hasRules = isPage && responseHeaders.some(({ name }) => RULES.test(name));
    const isRead = this.config.modifyObstructiveCode !== false && (!isPage || /html/i.test(type));
    if ((!hasRules && !isRead) || responseHeaders.some(({ name, value }) => /^content-disposition$/i.test(name) && /^\s*attachment/i.test(value))) return goOn();
    const read = await this.send('Fetch.getResponseBody', { requestId }).catch(() => null);
    if (!read) return goOn();
    const bytes = Buffer.from(read.body, read.base64Encoded ? 'base64' : 'utf8');
    const changed = isRead ? settled(bytes) : null;
    if (!hasRules && !changed) return goOn();
    const headers = responseHeaders.filter(({ name }) => !READ.test(name) && !(isPage && RULES.test(name)));
    return this.send('Fetch.fulfillRequest', { requestId, responseCode: responseStatusCode, responseHeaders: headers, body: (changed ?? bytes).toString('base64') });
  }

  #pass(requestId, request, changes = {}, more = {}) {
    if (this.#files && request && new URL(request.url).origin === this.#files.origin) {
      const { status, body, type, location } = fileFor(this.#files.folder, request.url);
      return this.send('Fetch.fulfillRequest', { requestId, responseCode: status, responseHeaders: listed({ 'content-type': type, ...(location && { location }) }), body: body.toString('base64') });
    }
    const { method, text } = this.#changes.get(requestId) ?? {};
    this.#changes.delete(requestId);
    const { url, headers, bytes, ...own } = { method, text, ...changes };
    const written = this.#headers.get(requestId);
    this.#headers.delete(requestId);
    const all = headers ? { ...(request && (written ?? lowered(request.headers))), ...headers } : written;
    const body = bytes ?? (own.text === undefined ? undefined : Buffer.from(own.text).toString('base64'));
    return this.send('Fetch.continueRequest', { requestId, ...more, ...(url && { url }), ...(own.method && { method: own.method }), ...(body !== undefined && { postData: body }), ...(all && { headers: listed(all) }) });
  }

  async #answered(params) {
    const { requestId, responseStatusCode, responseErrorReason, responseHeaders = [] } = params;
    this.#watched.set(requestId, params);
    if (responseErrorReason) {
      this.#watched.delete(requestId);
      this.tell({ news: { kind: 'failed', id: requestId, message: `net::ERR_${responseErrorReason.replace(/([a-z])([A-Z])/g, '$1_$2').toUpperCase()}` } });
      return this.send('Fetch.failRequest', { requestId, errorReason: responseErrorReason });
    }
    const headers = {};
    for (const { name, value } of responseHeaders) {
      const key = name.toLowerCase();
      headers[key] = key in headers ? [headers[key], value].flat() : value;
    }
    const isRedirect = responseStatusCode >= 300 && responseStatusCode < 400;
    const read = isRedirect || responseStatusCode === 204 ? null : await this.send('Fetch.getResponseBody', { requestId }).catch(() => null);
    const buffer = Buffer.from(read?.body ?? '', read?.base64Encoded ? 'base64' : 'utf8');
    const body = isText(headers['content-type']) ? { text: buffer.toString() } : { bytes: buffer.toString('base64') };
    return this.tell({ news: { kind: 'response', id: requestId, response: { status: responseStatusCode, headers, ...body } } });
  }

  /** The cookies of a host, whatever their path. */
  async #stored(url, domain) {
    const { cookies } = await this.send('Network.getAllCookies');
    const host = (domain ?? (url ? new URL(url).hostname : '')).replace(/^\./, '');
    const isFor = (own) => own.replace(/^\./, '') === host || (!domain && own.startsWith('.') && host.endsWith(own));
    return cookies.filter((one) => !host || isFor(one.domain));
  }

  /** A page that is left takes its requests along, also those that a test still thinks about. Answers whether this one was there. */
  async #unlessGone(sent) {
    try {
      await sent;
      return true;
    } catch (error) {
      if (!/Invalid InterceptionId/.test(error.message)) throw error;
      return false;
    }
  }

  #kinds = new Map();
  #kind(id) {
    if (!this.#kinds.has(id)) this.#kinds.set(id, Promise.withResolvers());
    return this.#kinds.get(id);
  }
  /** A paused `fetch` calls itself an XHR, and the news that it is sent may come later. */
  #kindOf(id) {
    return Promise.race([this.#kind(id).promise, new Promise((done) => setTimeout(done, 100, 'xhr'))]);
  }

  #logs = false;
  /** Tells what the scripts of the application ask for, as the log has it. */
  #logged(method, { requestId, type, frameId, request, redirectResponse, response, errorText, canceled }) {
    const say = (news) => this.tell({ news: { ...news, id: requestId } });
    const ended = ({ status, headers }) => say({ kind: 'got', status, headers });
    if (method === 'Network.requestWillBeSent') {
      if (type === 'Document' && redirectResponse && frameId !== this.#main) say({ kind: 'redirected', status: redirectResponse.status, url: request.url });
      if (!['XHR', 'Fetch'].includes(type) || frameId === this.#main || new URL(request.url).pathname.startsWith(OWN)) return;
      const about = { url: request.url.split('#')[0], method: request.method, headers: lowered(request.headers), resourceType: type.toLowerCase() };
      const routes = [...this.#routes].filter(([, matcher]) => matchesRequest(matcher, about)).map(([id]) => id);
      say({ kind: 'sent', isLed: Boolean(redirectResponse), routes, request: { ...about, headers: request.headers } });
    } else if (method === 'Network.responseReceived' && ['XHR', 'Fetch'].includes(type)) ended(response);
    else if (method === 'Network.loadingFailed' && ['XHR', 'Fetch'].includes(type)) say({ kind: 'lost', isGivenUp: Boolean(canceled), why: errorText });
  }

  /** What the page can ask for. */
  asked = {
    /** Answers when all that happened before has been told. */
    logRequests: ({ on }) => void (this.#logs = on),
    origins: () => [...this.#origins],
    routes: async ({ id, matcher, clear }) => {
      const before = this.#routes.size;
      if (clear) this.#routes.clear();
      else this.#routes.set(id, matcher);
      if (!before !== !this.#routes.size) await this.#listen();
    },
    goOn: async ({ id, changes, wantsResponse }) => {
      const response = this.#watched.get(id);
      this.#watched.delete(id);
      if (response) return this.#unlessGone(this.#show(response));
      if (wantsResponse) this.#watched.set(id, null);
      const isThere = await this.#unlessGone(this.#pass(id, null, changes, wantsResponse ? { interceptResponse: true } : {}));
      if (!isThere) this.#watched.delete(id);
      return isThere;
    },
    answer: async ({ id, status, headers, text, bytes, throttleKbps }) => {
      for (const known of [this.#headers, this.#changes, this.#watched]) known.delete(id);
      const given = listed(headers).filter(({ name }) => !RULES.test(name));
      let body = Buffer.from(bytes ?? text ?? '', bytes === undefined ? 'utf8' : 'base64');
      if (this.config.modifyObstructiveCode !== false && given.some(({ name, value }) => /^content-type$/i.test(name) && /html/i.test(value))) body = settled(body) ?? body;
      if (throttleKbps) await new Promise((next) => setTimeout(next, (body.length * 8) / throttleKbps));
      return this.#unlessGone(this.send('Fetch.fulfillRequest', { requestId: id, responseCode: status, responseHeaders: given, body: body.toString('base64') }));
    },
    fail: ({ id }) => this.#unlessGone(this.send('Fetch.failRequest', { requestId: id, errorReason: 'Failed' })),
    visitWith: async ({ url, method, headers, body, auth, isFirst = false }) => {
      this.#cookies.visits(url);
      const more = { accept: 'text/html,*/*', ...lowered(headers ?? {}) };
      if (auth) more.authorization = `Basic ${Buffer.from(`${auth.username}:${auth.password}`).toString('base64')}`;
      const isForm = body && typeof body === 'object';
      if (isForm) more['content-type'] ??= 'application/x-www-form-urlencoded';
      this.#visit = { method, isFirst, headers: more, ...(body && { text: isForm ? new URLSearchParams(body).toString() : String(body) }) };
    },
    whyNot: ({ url }) => whyNot(url, this.config.major),
    resize: ({ width, height }) => this.resize(width, height),
    begin: async ({ keeps }) => {
      this.#visit = null;
      this.#visits.clear();
      this.#heardOf.clear();
      if (this.#routes.size) await this.asked.routes({ clear: true });
      if (keeps) return;
      this.#origins.clear();
      // `cy.go` only finds the pages of its own test.
      await Promise.all([this.send('Page.resetNavigationHistory'), this.send('Network.clearBrowserCookies')]);
    },
    hover: ({ x, y }) => this.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y }),
    press: async ({ key }) => {
      const [name, code, number, text] = KEYS[key] ?? [key, /^[a-z]$/i.test(key) ? `Key${key.toUpperCase()}` : '', key.toUpperCase().charCodeAt(0), key];
      const about = { key: name, code, windowsVirtualKeyCode: number };
      await this.send('Input.dispatchKeyEvent', { type: text ? 'keyDown' : 'rawKeyDown', ...about, ...(text && { text }) });
      await this.send('Input.dispatchKeyEvent', { type: 'keyUp', ...about });
    },
    automation: ({ name, given }) => {
      if (name !== 'remote:debugger:protocol') throw new Error(`EveryTest cannot do Cypress.automation('${name}') yet.`);
      return this.send(given.command, given.params ?? {});
    },
    cookies: async ({ url, domain }) => {
      return (await this.#stored(url, domain)).map(shownCookie);
    },
    setCookies: ({ cookies }) => this.send('Network.setCookies', { cookies: cookies.map(ownCookie) }),
    clearCookies: async ({ url, domain, name }) => {
      if (!url && !domain) return void (await this.send('Network.clearBrowserCookies'));
      for (const one of await this.#stored(url, domain)) if (!name || one.name === name) await this.send('Network.deleteCookies', { name: one.name, domain: one.domain, path: one.path });
    },
  };

  /** What the application shows, for the report of a failure. `missing` is a selector that found nothing. */
  async view(missing) {
    const look = (selector) =>
      this.#call('look', { target: [{ kind: 'css', value: 'iframe[name="everytest-page"]' }, { kind: 'frame' }, { kind: 'css', value: selector }], timeout: 1000 });
    // jQuery knows selectors that the browser does not.
    const view = (missing && (await look(missing).catch(() => null))) || (await look('html').catch(({ message }) => void console.error(`EveryTest could not look at the page: ${message}`)));
    return view?.url === 'about:blank' && !view.outline.length ? null : view;
  }

  /** What the page looks like now, for those who watch. */
  glance() {
    return this.#call('glance', { timeout: 1000 });
  }

  async picture(clip) {
    const { data } = await this.send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: true, clip: { ...clip, scale: 1 } });
    return Buffer.from(data, 'base64');
  }

  jar = {
    read: async (url) => {
      const { cookies } = await this.send('Network.getCookies', { urls: [url] });
      return cookies.map(({ name, value }) => `${name}=${value}`).join('; ');
    },
    write: async (url, lines) => {
      for (const line of lines) await this.#cookies.write(line, new URL(url));
    },
  };
}

const KEYS = {
  Tab: ['Tab', 'Tab', 9], Enter: ['Enter', 'Enter', 13, '\r'], Escape: ['Escape', 'Escape', 27], Space: [' ', 'Space', 32, ' '], Backspace: ['Backspace', 'Backspace', 8], Delete: ['Delete', 'Delete', 46], Insert: ['Insert', 'Insert', 45],
  ArrowDown: ['ArrowDown', 'ArrowDown', 40], ArrowUp: ['ArrowUp', 'ArrowUp', 38], ArrowLeft: ['ArrowLeft', 'ArrowLeft', 37], ArrowRight: ['ArrowRight', 'ArrowRight', 39], Home: ['Home', 'Home', 36], End: ['End', 'End', 35], PageUp: ['PageUp', 'PageUp', 33], PageDown: ['PageDown', 'PageDown', 34],
};

const SAME_SITE = { None: 'no_restriction', Lax: 'lax', Strict: 'strict' };
const shownCookie = ({ name, value, path, secure, httpOnly, expires, domain, sameSite }) => ({
  name, value, path, secure, httpOnly, ...(expires > 0 && { expiry: expires }), domain, ...(sameSite && { sameSite: SAME_SITE[sameSite] }),
});
const ownCookie = ({ name, value, path, secure, httpOnly, expiry, domain, sameSite, url }) => ({
  name, value, path, secure, httpOnly, ...(expiry !== undefined && { expires: expiry }), ...(domain ? { domain } : { url }), ...(sameSite && sameSite !== 'unspecified' && { sameSite: { no_restriction: 'None', none: 'None', lax: 'Lax', strict: 'Strict' }[String(sameSite).toLowerCase()] }),
});

/** Keeps a picture where Cypress would, and answers what it tells about it. */
export const keepPicture = async (tab, { folder, spec, name, titles, clip, blackout = [], overwrite = false, attempt = 0, isFailure = false }) => {
  const began = Date.now();
  const clean = (text) => text.replace(/[/\\?%*:|"<>]/g, '');
  const base = `${name ?? titles.map(clean).join(' -- ')}${isFailure ? ' (failed)' : ''}${attempt ? ` (attempt ${attempt + 1})` : ''}`.slice(0, 220);
  let path = join(folder, spec, `${base}.png`);
  for (let count = 1; !overwrite && existsSync(path); count++) path = join(folder, spec, `${base} (${count}).png`);
  const data = await tab.picture(clip);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, data);
  return {
    ...(name && { name }), blackout, dimensions: { width: data.readUInt32BE(16), height: data.readUInt32BE(20) }, duration: Date.now() - began, multipart: false, path, pixelRatio: 1, scaled: false, size: data.length, specName: spec, takenAt: new Date(began).toISOString(),
    testAttemptIndex: attempt, ...(isFailure && { testFailure: true }),
  };
};
