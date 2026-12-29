// Cookies of a site that is shown in our frame while the page around it is of another host. The browser takes such a site for a
// third party and keeps most of its cookies from it. In Cypress the application is on its own, so here its cookies are carried.

const siteOf = ({ protocol, hostname }) => {
  const labels = hostname.split('.');
  // Without a list of all public suffixes: `co.uk` and its like are told by their length.
  const count = /^[\d.]+$|:/.test(hostname) ? labels.length : labels.at(-1).length === 2 && labels.at(-2)?.length <= 3 ? 3 : 2;
  return `${protocol}//${labels.slice(-count).join('.')}`;
};
const withoutHash = (url) => url.split('#')[0];
/** What the browser says when only the page around is the reason. */
const isKeptOut = ({ blockedReasons }) => blockedReasons.length > 0 && blockedReasons.every((reason) => /SameSite|ThirdParty/.test(reason) && !/NoneInsecure/.test(reason));

/** A cookie as a server or a script sets it, or null when that address may not. */
export const cookieFrom = (line, url) => {
  const [first, ...rest] = line.split(';');
  const at = first.indexOf('=');
  const more = Object.fromEntries(rest.map((part) => part.trim().split(/=(.*)/s)).map(([name, value]) => [name.toLowerCase(), value ?? '']));
  const folder = url.pathname.slice(0, Math.max(1, url.pathname.lastIndexOf('/')));
  const cookie = { name: first.slice(0, Math.max(0, at)).trim(), value: first.slice(at + 1).trim(), url: url.origin, path: more.path?.startsWith('/') ? more.path : folder, secure: 'secure' in more, httpOnly: 'httponly' in more };
  const domain = more.domain?.replace(/^\./, '').toLowerCase();
  if (domain && domain !== url.hostname && !url.hostname.endsWith(`.${domain}`)) return null;
  if (domain) cookie.domain = `.${domain}`;
  if (more['max-age']) cookie.expires = Date.now() / 1000 + Number(more['max-age']);
  else if (more.expires) cookie.expires = Date.parse(more.expires) / 1000;
  if (/^(strict|lax|none)$/i.test(more.samesite ?? '')) cookie.sameSite = more.samesite[0].toUpperCase() + more.samesite.slice(1).toLowerCase();
  return cookie;
};

/** Runs in each page before its own scripts: in one that the browser takes for a third party, `document.cookie` asks us. */
export const COOKIES_IN_PAGE = `(() => {
  const above = [...location.ancestorOrigins].map((origin) => new URL(origin));
  const top = above.pop();
  if (!top || !/^http/.test(location.protocol) || (top.hostname === location.hostname && top.protocol === location.protocol) || above.some(({ hostname }) => hostname !== location.hostname)) return;
  const { open, send } = XMLHttpRequest.prototype;
  const ask = (name, value) => {
    const request = new XMLHttpRequest();
    open.call(request, 'GET', location.origin + '/__everytest/cookies?' + new URLSearchParams({ url: location.href, [name]: value }), false);
    send.call(request);
    return request.responseText;
  };
  const own = Object.getOwnPropertyDescriptor(Document.prototype, 'cookie');
  Object.defineProperty(Document.prototype, 'cookie', {
    ...own,
    get() { try { return ask('read', ''); } catch { return own.get.call(this); } },
    set(line) { try { ask('write', line); } catch { own.set.call(this, line); } },
  });
  // Whether a request takes cookies along is not seen from outside, so what is not usual is told.
  const tell = (address, credentials) => {
    try {
      const { origin, href } = new URL(address, document.baseURI);
      if (credentials === (origin === location.origin ? 'omit' : 'include')) ask('unusual', href);
    } catch {}
  };
  const { fetch } = window;
  window.fetch = function (input, options) {
    const isRequest = input instanceof Request;
    tell(isRequest ? input.url : input, options?.credentials ?? (isRequest ? input.credentials : 'same-origin'));
    return fetch.apply(this, arguments);
  };
  const addresses = new WeakMap();
  XMLHttpRequest.prototype.open = function (method, address) {
    addresses.set(this, address);
    return open.apply(this, arguments);
  };
  XMLHttpRequest.prototype.send = function () {
    if (this.withCredentials) tell(addresses.get(this), 'include');
    return send.apply(this, arguments);
  };
})();`;

export class Cookies {
  #send;
  #top = null;
  /** The address of the application's page, when it has one. */
  #page = null;
  #frames = new Map();
  /** The address of a visit: it comes from nowhere, so it gets all cookies. */
  #visit = null;
  #unusual = [];
  /** By request: whether its cookies are ours to carry, and what the browser tells about each of its answers. */
  #requests = new Map();

  constructor(send) {
    this.#send = send;
  }
  begin(origin) {
    this.#top = new URL(origin);
    this.#page = null;
  }
  visits(url) {
    this.#visit = withoutHash(url);
  }
  isElsewhere(url) {
    return this.#top !== null && /^http/.test(url.protocol) && (url.hostname !== this.#top.hostname || url.protocol !== this.#top.protocol);
  }
  get isAway() {
    return this.#page !== null && this.isElsewhere(this.#page);
  }

  event(method, params) {
    if (method === 'Page.frameAttached') this.#frames.set(params.frameId, { parent: params.parentFrameId, url: null });
    else if (method === 'Page.frameDetached' && params.reason !== 'swap') this.#frames.delete(params.frameId);
    else if (method === 'Page.frameNavigated') {
      const { id, parentId, url, name } = params.frame;
      const address = /^https?:/.test(url) ? new URL(url) : null;
      this.#frames.set(id, { parent: parentId, url: address });
      if (name === 'everytest-page') this.#page = address;
    } else if (method === 'Network.requestWillBeSentExtraInfo') this.#answers(params.requestId).push(Promise.withResolvers());
    else if (method === 'Network.responseReceivedExtraInfo') this.#answers(params.requestId).at(-1)?.resolve(params.blockedCookies);
    else if (method === 'Network.loadingFinished' || method === 'Network.loadingFailed') this.#requests.delete(params.requestId);
  }
  #of(id) {
    if (!this.#requests.has(id)) this.#requests.set(id, { answers: [], read: 0 });
    return this.#requests.get(id);
  }
  #answers(id) {
    return this.#of(id).answers;
  }

  /** Whether this is the application going to another page. */
  isJourney({ resourceType, frameId }) {
    const parent = this.#frames.get(frameId)?.parent;
    return resourceType === 'Document' && parent !== undefined && this.#frames.get(parent)?.parent === undefined;
  }

  /** Which cookies a request gets as if there were no page around the application: null when the browser knows by itself. */
  #share(params, url) {
    const { request, resourceType, frameId, networkId } = params;
    if (this.isJourney(params)) {
      const isVisit = this.#visit === withoutHash(request.url);
      this.#visit = null;
      if (!this.isElsewhere(url)) return null;
      if (isVisit || !this.#page || siteOf(this.#page) === siteOf(url)) return 'all';
      return /^(GET|HEAD)$/.test(request.method) ? 'followed' : 'posted';
    }
    const from = this.#frames.get(frameId)?.url ?? this.#page;
    if (!this.isAway || request.method === 'OPTIONS' || siteOf(url) !== siteOf(this.#page) || siteOf(from) !== siteOf(this.#page)) return null;
    if (!['XHR', 'Fetch', 'Font'].includes(resourceType)) return 'all';
    const about = this.#of(networkId);
    if (about.isUnusual === undefined) {
      const at = this.#unusual.indexOf(withoutHash(request.url));
      about.isUnusual = at >= 0;
      if (at >= 0) this.#unusual.splice(at, 1);
    }
    return (url.origin === from.origin) !== about.isUnusual ? 'all' : null;
  }

  /** The `cookie` header for a request, or undefined when it is not for us to write. */
  async header(params) {
    const url = new URL(params.request.url);
    const share = this.#share(params, url);
    this.#of(params.networkId).isCarried = share !== null;
    if (share === null) return undefined;
    const { cookies } = await this.#send('Network.getCookies', { urls: [url.href] });
    return cookies
      .filter(({ sameSite }) => share === 'all' || (sameSite !== 'Strict' && (share === 'followed' || sameSite !== 'Lax')))
      .map(({ name, value }) => (name ? `${name}=${value}` : value))
      .join('; ');
  }

  /** Keeps what a response sets and the browser refused, before the page gets the response. */
  async keep({ networkId, request }) {
    const about = this.#requests.get(networkId);
    // An answer out of the browser's cache has nothing new to tell.
    if (!about?.isCarried || about.read === about.answers.length) return;
    about.read = about.answers.length;
    const blocked = await Promise.race([about.answers.at(-1).promise, new Promise((resolve) => setTimeout(resolve, 1000, []).unref())]);
    for (const one of blocked) if (isKeptOut(one)) await this.write(one.cookieLine, new URL(request.url));
  }

  async write(line, url) {
    const cookie = cookieFrom(line, url);
    if (cookie) await this.#send('Network.setCookies', { cookies: [cookie] }).catch(() => {});
  }

  /** What `COOKIES_IN_PAGE` asks. */
  async asked(query) {
    const url = new URL(query.get('url'));
    if (query.has('unusual')) this.#unusual.push(withoutHash(query.get('unusual')));
    else if (query.has('write')) {
      if (!/;\s*httponly\s*(;|$)/i.test(query.get('write'))) await this.write(query.get('write'), url);
    } else {
      const { cookies } = await this.#send('Network.getCookies', { urls: [url.href] });
      return cookies.filter(({ httpOnly }) => !httpOnly).map(({ name, value }) => (name ? `${name}=${value}` : value)).join('; ');
    }
    return '';
  }
}
