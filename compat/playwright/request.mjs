// API requests: `request`, `page.request`, and `playwright.request.newContext()`.
import { ReadStream } from 'node:fs';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import http from 'node:http';
import https from 'node:https';
import { isIP } from 'node:net';
import { dirname } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { brotliDecompressSync, gunzipSync, inflateRawSync, inflateSync } from 'node:zlib';
import { EngineError } from './connection.mjs';
import { apiCall, current, now, perform, strictApi, timeLeft } from './current.mjs';

/** Options that change what a server sees. Ignoring one would test something else. */
const UNSUPPORTED = ['clientCertificates', 'proxy'];
/** The options of a test that its API requests follow. */
export const REQUEST_OPTIONS = ['baseURL', 'extraHTTPHeaders', 'httpCredentials', 'ignoreHTTPSErrors', 'storageState', 'userAgent', ...UNSUPPORTED];

/** A connection that waited 4 seconds is not used again, as in Rust: many servers close theirs after 5. */
const KEPT = { keepAlive: true, timeout: 4000 };
const AGENTS = { 'http:': new http.Agent(KEPT), 'https:': new https.Agent(KEPT) };

// --- cookies ---

const isLocal = (host) => host === 'localhost' || host.endsWith('.localhost') || host === '127.0.0.1' || host === '[::1]';

function inDomain(host, domain) {
  return domain.startsWith('.') ? host === domain.slice(1) || host.endsWith(domain) : host === domain;
}

export function isSentTo(cookie, url) {
  const under = cookie.path.endsWith('/') ? cookie.path : `${cookie.path}/`;
  return inDomain(url.hostname, cookie.domain) && `${url.pathname}/`.startsWith(under) &&
    (!cookie.secure || url.protocol === 'https:' || isLocal(url.hostname));
}

/** A Set-Cookie header as a browser at `url` would store it, or nothing when it would refuse. */
function parseCookie(header, url) {
  const [pair, ...attributes] = header.split(';').map((part) => part.trim());
  const at = pair.indexOf('=');
  if (at < 1) return undefined;
  const cookie = {
    name: pair.slice(0, at).trim(), value: pair.slice(at + 1).trim(), domain: url.hostname,
    path: url.pathname.slice(0, url.pathname.lastIndexOf('/')) || '/', expires: -1, httpOnly: false, secure: false, sameSite: 'Lax',
  };
  let maxAge;
  for (const attribute of attributes) {
    const [name, ...rest] = attribute.split('=');
    const value = rest.join('=').trim();
    switch (name.trim().toLowerCase()) {
      case 'domain': {
        const domain = value.replace(/^\./, '').toLowerCase();
        if (domain && !(isIP(domain) && domain === url.hostname)) cookie.domain = `.${domain}`;
        break;
      }
      case 'path': if (value.startsWith('/')) cookie.path = value; break;
      case 'expires': if (!Number.isNaN(Date.parse(value))) cookie.expires = Date.parse(value) / 1000; break;
      case 'max-age': if (/^-?\d+$/.test(value)) maxAge = Number(value); break;
      case 'httponly': cookie.httpOnly = true; break;
      case 'secure': cookie.secure = true; break;
      case 'samesite': cookie.sameSite = { strict: 'Strict', none: 'None' }[value.toLowerCase()] ?? 'Lax'; break;
    }
  }
  if (maxAge !== undefined) cookie.expires = maxAge > 0 ? now() / 1000 + maxAge : 0;
  return inDomain(url.hostname, cookie.domain) ? cookie : undefined;
}

/** The cookies of an API context of its own; one that belongs to a page uses the browser's instead. */
class CookieJar {
  #cookies;
  constructor(cookies = []) {
    this.#cookies = cookies.map((cookie) => ({ ...cookie }));
  }
  async read() {
    const seconds = now() / 1000;
    this.#cookies = this.#cookies.filter(({ expires }) => expires === undefined || expires === -1 || expires > seconds);
    return this.#cookies;
  }
  async write(cookie) {
    const same = ({ name, domain, path }) => name === cookie.name && domain === cookie.domain && path === cookie.path;
    this.#cookies = [...this.#cookies.filter((other) => !same(other)), cookie];
  }
}

// --- sending ---

const has = (headers, name) => Object.keys(headers).some((key) => key.toLowerCase() === name);

/** `headers` with each of `more` replacing its namesake, whatever its case. */
function withHeaders(headers, more = {}) {
  const merged = { ...headers };
  for (const [name, value] of Object.entries(more)) {
    if (value === undefined) continue;
    for (const key of Object.keys(merged)) if (key.toLowerCase() === name.toLowerCase()) delete merged[key];
    merged[name] = String(value);
  }
  return merged;
}

async function encodeBody({ data, form, multipart }, headers) {
  if ([data, form, multipart].filter((body) => body !== undefined).length > 1) throw new Error('only one of "data", "form" and "multipart" can be given');
  if (form !== undefined) {
    const fields = form instanceof FormData ? [...form] : Object.entries(form).filter(([, value]) => value !== undefined);
    return { type: 'application/x-www-form-urlencoded', body: Buffer.from(String(new URLSearchParams(fields.map(([name, value]) => [name, String(value)])))) };
  }
  if (multipart !== undefined) {
    const encoded = new Response(multipart instanceof FormData ? multipart : await toFormData(multipart));
    return { type: encoded.headers.get('content-type'), body: Buffer.from(await encoded.arrayBuffer()) };
  }
  if (data === undefined) return {};
  if (Buffer.isBuffer(data)) return { type: 'application/octet-stream', body: data };
  if (typeof data !== 'string') return { type: 'application/json', body: Buffer.from(JSON.stringify(data)) };
  const type = Object.entries(headers).find(([name]) => name.toLowerCase() === 'content-type')?.[1] ?? 'application/octet-stream';
  return { type, body: Buffer.from(type.includes('application/json') && !isJson(data) ? JSON.stringify(data) : data) };
}

function isJson(text) {
  try {
    JSON.parse(text);
    return true;
  } catch {
    return false;
  }
}

async function toFormData(fields) {
  const form = new FormData();
  for (const [name, value] of Object.entries(fields)) {
    if (value === undefined) continue;
    if (value instanceof ReadStream) form.append(name, new File([Buffer.concat(await value.toArray())], String(value.path).split('/').at(-1)));
    else if (value?.buffer) form.append(name, new File([value.buffer], value.name, { type: value.mimeType }));
    else form.append(name, value instanceof Blob ? value : String(value));
  }
  return form;
}

const DECODERS = {
  gzip: gunzipSync,
  'x-gzip': gunzipSync,
  br: brotliDecompressSync,
  // Some servers leave out the zlib wrapper that the name asks for.
  deflate: (body) => ((body[0] & 0x0f) === 8 ? inflateSync(body) : inflateRawSync(body)),
};

/** One request and its whole answer; redirects are the caller's. */
function send(url, { method, headers, body, insecure, signal }) {
  return new Promise((resolve, reject) => {
    const { request } = url.protocol === 'https:' ? https : http;
    const outgoing = request(url, { method, headers, agent: AGENTS[url.protocol], rejectUnauthorized: !insecure, signal }, (incoming) => {
      const chunks = [];
      incoming.on('data', (chunk) => chunks.push(chunk));
      incoming.on('error', reject);
      incoming.on('end', () => {
        const raw = Buffer.concat(chunks);
        const decode = raw.length ? DECODERS[incoming.headers['content-encoding']?.toLowerCase()] : undefined;
        const pairs = [];
        for (let i = 0; i < incoming.rawHeaders.length; i += 2) pairs.push({ name: incoming.rawHeaders[i], value: incoming.rawHeaders[i + 1] });
        try {
          resolve({ status: incoming.statusCode, statusText: incoming.statusMessage, headers: pairs, location: incoming.headers.location, body: decode ? decode(raw) : raw });
        } catch (error) {
          reject(error);
        }
      });
    });
    outgoing.on('error', reject);
    outgoing.end(body);
  });
}

/** Sends again what was cut off, as often as `retries` allows. */
async function sendReliably(url, request, retries) {
  for (let tried = 0; ; tried++) {
    try {
      return await send(url, request);
    } catch (error) {
      if (request.signal.aborted || !retries) throw error;
      if (tried === retries) throw new EngineError({ message: `Failed after ${tried + 1} attempt(s): ${error.message || error.code}` });
      if (error.code !== 'ECONNRESET') throw error;
      await sleep(250 * 2 ** tried, undefined, { signal: request.signal });
    }
  }
}

// --- the API ---

export class APIResponse {
  #answer;
  #url;
  constructor(url, answer) {
    this.#url = url;
    this.#answer = answer;
    return strictApi(this, 'response');
  }
  url() {
    return this.#url;
  }
  status() {
    return this.#answer.status;
  }
  statusText() {
    return this.#answer.statusText;
  }
  ok() {
    return this.status() >= 200 && this.status() < 300;
  }
  headersArray() {
    return this.#answer.headers;
  }
  headers() {
    const merged = {};
    for (const { name, value } of this.#answer.headers) {
      const key = name.toLowerCase();
      merged[key] = key in merged ? `${merged[key]}${key === 'set-cookie' ? '\n' : ', '}${value}` : value;
    }
    return merged;
  }
  async body() {
    if (!this.#answer.body) throw new Error('the response has been disposed');
    return this.#answer.body;
  }
  async text() {
    return (await this.body()).toString('utf8');
  }
  async json() {
    return JSON.parse(await this.text());
  }
  async dispose() {
    this.#answer.body = undefined;
  }
}

/** What the server answered, for people and agents reading a failure. */
export async function describeResponse(response) {
  const text = await response.text();
  return `${response.status()} ${response.statusText()} from ${response.url()}${text ? `\n\n${text.slice(0, 1000)}` : ''}`;
}

export async function readState(state) {
  return typeof state === 'string' ? JSON.parse(await readFile(state, 'utf8')) : state;
}
export async function saveState(state, path) {
  if (path) {
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, JSON.stringify(state, null, 2));
  }
  return state;
}

export class APIRequestContext {
  #options;
  #jar;
  #disposed = false;

  static {
    for (const name of ['delete', 'get', 'head', 'patch', 'post', 'put']) {
      this.prototype[name] = function (url, options = {}) {
        return this.#call(name, url, name, options);
      };
    }
  }

  constructor(options, jar) {
    const unsupported = UNSUPPORTED.filter((name) => options[name] !== undefined && options[name] !== null);
    if (unsupported.length) throw new Error(`the option "${unsupported.join('", "')}" is not supported for API requests by EveryTest yet`);
    this.#options = options;
    this.#jar = jar;
    return strictApi(this, 'request');
  }

  static async open(options) {
    const { storageState } = options;
    const state = await readState(storageState);
    return new APIRequestContext(options, new CookieJar(state?.cookies));
  }

  fetch(url, options = {}) {
    return this.#call('fetch', url, options.method ?? 'GET', options);
  }

  #call(name, url, method, options) {
    if (typeof url !== 'string') throw new Error(`request.${name}() with a Request is not supported by EveryTest yet`);
    const send = async () => {
      if (this.#disposed) throw new EngineError({ message: 'the request context has been disposed' });
      const limit = timeLeft(options.timeout ?? this.#options.timeout ?? 30_000);
      const signal = AbortSignal.timeout(Math.min(limit, 2 ** 31 - 1));
      try {
        return await this.#fetch(url, method.toUpperCase(), options, signal);
      } catch (error) {
        if (signal.aborted) throw new EngineError({ code: 'timeout', message: `no complete answer within ${limit}ms` });
        // Node gathers the failures of every address it tried.
        throw error instanceof EngineError ? error : new EngineError({ message: error.message || error.errors?.map(({ message }) => message).join(', ') || error.code });
      }
    };
    const { timeout, ...asked } = options;
    return apiCall(`request.${name}('${url}')`, () => perform(JSON.stringify([method, url, asked]), {}, send));
  }

  async #fetch(address, method, options, signal) {
    const { baseURL, extraHTTPHeaders, userAgent, httpCredentials, ignoreHTTPSErrors } = this.#options;
    let url = new URL(address, baseURL);
    if (options.params) {
      const { params } = options;
      const listed = typeof params === 'string' || params instanceof URLSearchParams ? params : Object.entries(params).filter(([, value]) => value !== undefined);
      for (const [name, value] of new URLSearchParams(listed)) url.searchParams.append(name, value);
    }
    let headers = withHeaders({ 'user-agent': userAgent ?? (await this.#jar.userAgent?.()) ?? 'EveryTest', accept: '*/*', 'accept-encoding': 'gzip,deflate,br' }, extraHTTPHeaders);
    headers = withHeaders(headers, options.headers);
    let { type, body } = await encodeBody(options, headers);
    if (body && !has(headers, 'content-type')) headers['content-type'] = type;
    if (!has(headers, 'authorization') && httpCredentials?.send === 'always') Object.assign(headers, this.#authorization(url));

    const allowed = options.maxRedirects ?? this.#options.maxRedirects ?? 20;
    for (let redirects = 0; ; redirects++) {
      const request = { method, body, insecure: options.ignoreHTTPSErrors ?? ignoreHTTPSErrors, signal };
      const ask = async (more) => {
        const complete = withHeaders(headers, { ...(body || !['GET', 'HEAD'].includes(method) ? { 'content-length': body?.length ?? 0 } : {}), ...more });
        const cookies = (await this.#jar.read()).filter((cookie) => isSentTo(cookie, url));
        if (cookies.length && !has(headers, 'cookie')) complete.cookie = cookies.map(({ name, value }) => `${name}=${value}`).join('; ');
        const answer = await sendReliably(url, { ...request, headers: complete }, options.maxRetries ?? 0);
        for (const { name, value } of answer.headers) {
          const cookie = name.toLowerCase() === 'set-cookie' ? parseCookie(value, url) : undefined;
          if (cookie) await this.#jar.write(cookie);
        }
        return answer;
      };
      let answer = await ask();
      const authorization = answer.status === 401 && !has(headers, 'authorization') ? this.#authorization(url) : undefined;
      if (authorization) answer = await ask(authorization);

      if (![301, 302, 303, 307, 308].includes(answer.status) || !answer.location || allowed === 0) {
        const response = new APIResponse(url.href, answer);
        if ((options.failOnStatusCode ?? this.#options.failOnStatusCode) && !response.ok()) throw new EngineError({ message: await describeResponse(response) });
        return response;
      }
      if (redirects >= allowed) throw new EngineError({ message: `more than ${allowed} redirects` });
      const next = new URL(answer.location, url);
      const drop = next.origin === url.origin ? ['cookie'] : ['cookie', 'authorization', 'host'];
      if ((answer.status === 303 && !['GET', 'HEAD'].includes(method)) || (answer.status < 303 && method === 'POST')) {
        method = 'GET';
        body = undefined;
        drop.push('content-type', 'content-length', 'content-encoding');
      }
      headers = Object.fromEntries(Object.entries(headers).filter(([name]) => !drop.includes(name.toLowerCase())));
      url = next;
    }
  }

  #authorization(url) {
    const { username, password, origin } = this.#options.httpCredentials ?? {};
    if (username === undefined || (origin && new URL(origin).origin !== url.origin)) return undefined;
    return { authorization: `Basic ${Buffer.from(`${username}:${password}`).toString('base64')}` };
  }

  async storageState({ path } = {}) {
    if (this.#jar.storageState) return this.#jar.storageState({ path });
    return saveState({ cookies: await this.#jar.read(), origins: [] }, path);
  }

  async dispose() {
    this.#disposed = true;
  }
}

/** What `playwright.request` is; its contexts start from the options of the running test. */
export const request = strictApi({ newContext: (options) => APIRequestContext.open({ ...current.requestDefaults, ...options }) }, 'playwright.request');
