// Requests, responses and routes as Playwright's tests see them, built from what the browser plugin tells.
import { readFile } from 'node:fs/promises';
import { extname } from 'node:path';
import { current, strictApi } from './current.mjs';

const lowerCase = (headers) => Object.fromEntries(Object.entries(headers).map(([name, value]) => [name.toLowerCase(), value]));
const listed = (headers) => Object.entries(headers).flatMap(([name, value]) => String(value).split('\n').map((one) => ({ name, value: one })));

function bodyOf({ body, text }) {
  if (body.length) return Buffer.concat(body.map((piece) => Buffer.from(piece, 'base64')));
  return text == null ? null : Buffer.from(text);
}

/** What requests and responses have in common. */
class Headed {
  constructor(headers) {
    this._headers = lowerCase(headers);
  }
  headers() {
    return { ...this._headers };
  }
  /** With the ones the browser only knows once the message is sent, such as cookies. */
  async allHeaders() {
    await this._complete?.();
    return { ...this._headers, ...lowerCase(this._extra ?? {}) };
  }
  async headersArray() {
    return listed(await this.allHeaders());
  }
  async headerValue(name) {
    return (await this.allHeaders())[name.toLowerCase()] ?? null;
  }
}

export class Request extends Headed {
  #raw;
  #from;
  _to = null;
  _response = null;
  _failure = null;
  /** Settles once the answer is complete, or will never be. */
  _ended = Promise.withResolvers();
  constructor(page, raw, from = null) {
    super(raw.request.headers);
    this.#raw = raw;
    this.#from = from;
    this._page = page;
    this._changes = {};
    this._api = strictApi(this, 'request');
  }
  _complete() {
    return this._ended.promise;
  }
  url() {
    return this._changes.url ?? this.#raw.request.url;
  }
  method() {
    return this._changes.method ?? this.#raw.request.method;
  }
  headers() {
    return this._changes.headers ? lowerCase(this._changes.headers) : super.headers();
  }
  resourceType() {
    const known = { cspviolationreport: 'cspreport', preflight: 'preflight', signedexchange: 'other', fedcm: 'other', prefetch: 'other', '': 'other' };
    return known[this.#raw.kind] ?? this.#raw.kind;
  }
  isNavigationRequest() {
    return this.#raw.navigation ?? this.#raw.kind === 'document';
  }
  postDataBuffer() {
    return this._changes.postData ?? bodyOf(this.#raw.request);
  }
  postData() {
    return this.postDataBuffer()?.toString('utf8') ?? null;
  }
  postDataJSON() {
    const text = this.postData();
    if (!text) return null;
    if (this.headers()['content-type']?.includes('application/x-www-form-urlencoded')) return Object.fromEntries(new URLSearchParams(text));
    try {
      return JSON.parse(text);
    } catch {
      throw new Error(`POST data is not a valid JSON object: ${text}`);
    }
  }
  frame() {
    return this._page._frame(this.#raw.frame);
  }
  redirectedFrom() {
    return this.#from?._api ?? null;
  }
  redirectedTo() {
    return this._to?._api ?? null;
  }
  failure() {
    return this._failure && { errorText: this._failure };
  }
  async response() {
    if (this.#raw.navigation === undefined) throw new Error('route.request().response() is not supported by EveryTest yet; use page.waitForResponse()');
    if (!this._response) await this._ended.promise;
    return this._response?._api ?? null;
  }
}

export class Response extends Headed {
  #raw;
  _isOfNavigation = false;
  constructor(request, raw) {
    super(raw.headers);
    this.#raw = raw;
    this._request = request;
    request._response = this;
    this._api = strictApi(this, 'response', () => {
      // The page is loaded again before the test goes on, and may come with another answer then.
      if (this._isOfNavigation && current.journal) current.journal.cannotRepeat = true;
    });
  }
  _complete() {
    return this._request._ended.promise;
  }
  request() {
    return this._request._api;
  }
  frame() {
    return this._request.frame();
  }
  url() {
    return this.#raw.url;
  }
  status() {
    return this.#raw.status;
  }
  statusText() {
    return this.#raw.statusText;
  }
  ok() {
    return this.status() >= 200 && this.status() < 300;
  }
  fromServiceWorker() {
    return this.#raw.fromServiceWorker;
  }
  async finished() {
    await this._request._ended.promise;
    return this._request._failure ? new Error(this._request._failure) : null;
  }
  async body() {
    await this._request._ended.promise;
    if (this._request._failure) throw new Error(`the response failed: ${this._request._failure}`);
    if (this._request._to) throw new Error('Response body is unavailable for redirect responses');
    const { body, encoded } = await this._request._page._call('response_body', { id: this._request._id });
    return Buffer.from(body, encoded ? 'base64' : 'utf8');
  }
  async text() {
    return (await this.body()).toString('utf8');
  }
  async json() {
    return JSON.parse(await this.text());
  }
}

/** Follows the requests of a page, and tells of them as they go on. */
export class Traffic {
  #page;
  #emit;
  #requests = new Map();
  /** The last request for a document of each frame; the main one has no id. */
  #documents = new Map();
  constructor(page, emit) {
    this.#page = page;
    this.#emit = emit;
  }

  forgetDocument(frame) {
    this.#documents.delete(frame);
  }
  /** The answer that brought the document, or null if none was asked for since it was forgotten. */
  async document(frame) {
    const request = this.#documents.get(frame);
    const response = (await request?.response()) ?? null;
    if (response) request._response._isOfNavigation = true;
    return response;
  }

  hear(event, data) {
    const request = this.#requests.get(data.id);
    if (event === 'request') {
      if (data.redirected && request) this.#respond(request, data.redirected);
      const next = new Request(this.#page, data, data.redirected ? request : null);
      next._id = data.id;
      if (data.redirected && request) {
        this.#end(request);
        request._to = next;
      }
      this.#requests.set(data.id, next);
      if (data.navigation) this.#documents.set(data.frame ?? undefined, next);
      this.#emit('request', next._api);
    } else if (!request) {
      // It began before anyone listened.
    } else if (event === 'response') this.#respond(request, data.response);
    else if (event === 'headers') {
      const of = data.of === 'request' ? request : request._response;
      if (of) of._extra = data.headers;
      else request._early = data.headers;
    } else if (event === 'request_ended') this.#end(request, data.error);
  }

  #respond(request, raw) {
    const response = new Response(request, raw);
    response._extra = request._early;
    this.#emit('response', response._api);
  }

  #end(request, error) {
    if (error) request._failure = error;
    request._ended.resolve();
    this.#emit(error ? 'requestfailed' : 'requestfinished', request._api);
  }
}

// --- routes ---

const ABORT_REASONS = {
  aborted: 'Aborted', accessdenied: 'AccessDenied', addressunreachable: 'AddressUnreachable', blockedbyclient: 'BlockedByClient',
  blockedbyresponse: 'BlockedByResponse', connectionaborted: 'ConnectionAborted', connectionclosed: 'ConnectionClosed',
  connectionfailed: 'ConnectionFailed', connectionrefused: 'ConnectionRefused', connectionreset: 'ConnectionReset',
  failed: 'Failed', internetdisconnected: 'InternetDisconnected', namenotresolved: 'NameNotResolved', timedout: 'TimedOut',
};
const TYPES = {
  '.css': 'text/css', '.gif': 'image/gif', '.html': 'text/html', '.jpeg': 'image/jpeg', '.jpg': 'image/jpeg', '.js': 'text/javascript',
  '.json': 'application/json', '.mjs': 'text/javascript', '.pdf': 'application/pdf', '.png': 'image/png', '.svg': 'image/svg+xml',
  '.txt': 'text/plain', '.wasm': 'application/wasm', '.webp': 'image/webp', '.woff2': 'font/woff2', '.xml': 'application/xml',
};

/** A held request, until the test decides about it. */
class Route {
  #id;
  #request;
  #decide;
  #turn;
  constructor(id, request, decide) {
    this.#id = id;
    this.#request = request;
    this.#decide = decide;
    this._api = strictApi(this, 'route');
  }

  /** Lets `handler` decide; answers whether it did, or left it to the next one. */
  async _offer(handler) {
    const { promise } = (this.#turn = Promise.withResolvers());
    const [, decided] = await Promise.all([handler(this._api, this.#request._api), promise]);
    return decided;
  }

  async #once(decided, decision) {
    if (!this.#turn) throw new Error('Route is already handled!');
    const turn = this.#turn;
    this.#turn = null;
    try {
      if (decision) await this.#decide(this.#id, decision);
    } finally {
      turn.resolve(decided);
    }
  }

  request() {
    return this.#request._api;
  }

  #change({ url, method, headers, postData } = {}) {
    const changes = { url, method, headers, postData: postData === undefined || Buffer.isBuffer(postData) ? postData : Buffer.from(typeof postData === 'string' ? postData : JSON.stringify(postData)) };
    for (const [name, value] of Object.entries(changes)) if (value !== undefined) this.#request._changes[name] = value;
  }

  fallback(changes) {
    this.#change(changes);
    return this.#once(false);
  }

  continue(changes) {
    this.#change(changes);
    return this._continue();
  }
  _continue() {
    const { url, method, headers, postData } = this.#request._changes;
    const listing = headers && listed(Object.fromEntries(Object.entries(headers).filter(([, value]) => value !== undefined)));
    return this.#once(true, { continue: { url, method, headers: listing, postData: postData?.toString('base64') } });
  }

  abort(code = 'failed') {
    if (!ABORT_REASONS[code]) throw new Error(`unknown error code "${code}" for route.abort()`);
    return this.#once(true, { abort: { reason: ABORT_REASONS[code] } });
  }

  fetch({ url, method, headers, postData, ...options } = {}) {
    const request = this.#request;
    return request._page.request.fetch(url ?? request.url(), {
      method: method ?? request.method(), headers: headers ?? request.headers(), data: postData ?? request.postDataBuffer() ?? undefined, ...options,
    });
  }

  async fulfill({ response, status = response?.status() ?? 200, headers = response?.headers() ?? {}, contentType, body, json, path } = {}) {
    if (json !== undefined && body !== undefined) throw new Error('Can specify either body or json parameters');
    const sent = lowerCase(headers);
    let content = body;
    if (json !== undefined) {
      content = JSON.stringify(json);
      sent['content-type'] ??= 'application/json';
    } else if (path) {
      content = await readFile(path);
      sent['content-type'] ??= TYPES[extname(path).toLowerCase()] ?? 'application/octet-stream';
    } else if (body === undefined && response) content = await response.body();
    if (contentType) sent['content-type'] = contentType;
    const bytes = Buffer.from(content ?? '');
    if (response) delete sent['content-encoding'];
    sent['content-length'] = bytes.length;
    this.#allowOrigin(sent);
    return this.#once(true, { fulfill: { responseCode: status, responseHeaders: listed(sent), body: bytes.toString('base64') } });
  }

  /** Whoever answers for another origin means the page to be able to read it. */
  #allowOrigin(headers) {
    const { origin } = this.#request.headers();
    if (!origin || 'access-control-allow-origin' in headers || new URL(this.#request.url()).origin === origin) return;
    Object.assign(headers, { 'access-control-allow-origin': origin, 'access-control-allow-credentials': 'true', vary: 'Origin' });
  }

  /** The browser asks before some requests to other origins; a server that is not there cannot allow them. */
  _allowPreflight() {
    const { origin, 'access-control-request-method': method, 'access-control-request-headers': headers } = this.#request.headers();
    if (this.#request.method() !== 'OPTIONS' || !origin || !method) return undefined;
    const answer = { 'access-control-allow-origin': origin, 'access-control-allow-methods': method, 'access-control-allow-credentials': 'true' };
    if (headers) answer['access-control-allow-headers'] = headers;
    return this.#decide(this.#id, { fulfill: { responseCode: 204, responseHeaders: listed(answer), body: '' } });
  }
}

/** The routes of a page or a context. */
export class Routes {
  #routes = [];
  add(url, matches, handler, { times = Infinity } = {}) {
    this.#routes.unshift({ url, matches, handler, left: times, working: new Set(), isForgiven: false });
  }
  remove(url, handler) {
    const same = (route) => String(route.url) === String(url) && (!handler || route.handler === handler);
    this.#routes = this.#routes.filter((route) => !same(route));
  }
  clear() {
    this.#routes = [];
  }
  /** `unrouteAll`: what becomes of the handlers that still think about a request. */
  async clearAs(behavior = 'default') {
    const routes = this.#routes;
    this.clear();
    if (behavior === 'default') return;
    if (behavior === 'ignoreErrors') for (const route of routes) route.isForgiven = true;
    else await Promise.all(routes.flatMap(({ working }) => [...working]));
  }
  get patterns() {
    return this.#routes.map(({ url }) => holdPattern(url));
  }
  *matching(request) {
    for (const route of [...this.#routes]) {
      if (route.left <= 0 || route.isForgiven || !route.matches(request.url())) continue;
      if (--route.left <= 0) this.#routes = this.#routes.filter((other) => other !== route);
      yield route;
    }
  }
}

/** The browser's own patterns are simpler: this one matches at least what `url` does, and saves asking about the rest. */
function holdPattern(url) {
  if (typeof url !== 'string') return '*';
  const simple = url.replace(/[\\?]/g, '\\$&').replace(/\{[^}]*\}|\*+\/?/g, '*');
  return `${/^https?:/.test(url) || url.startsWith('*') ? '' : '*'}${simple.replace(/^(\.{0,2}\/)+/, '')}*`;
}

async function offer(route, rule) {
  const work = Promise.withResolvers();
  rule.working.add(work.promise);
  try {
    return await route._offer(rule.handler);
  } catch (error) {
    if (!rule.isForgiven) throw error;
    return false;
  } finally {
    rule.working.delete(work.promise);
    work.resolve();
  }
}

export async function handleRoute(page, data, decide, groups) {
  const request = new Request(page, data);
  const route = new Route(data.id, request, decide);
  if (route._allowPreflight()) return;
  for (const routes of groups) for (const rule of routes.matching(request)) if (await offer(route, rule)) return;
  // When this fails the request is gone already.
  await route._offer(() => route._continue()).catch(() => {});
}
