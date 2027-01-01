// The application, in a frame next to the tests, and what it tells about itself.

/** Whether this runs next to a page of another origin, for `cy.origin`. */
const isBridge = window !== window.top;

/** What a stopped clock must not touch. */
const pristine = {
  setTimeout: window.setTimeout.bind(window),
  clearTimeout: window.clearTimeout.bind(window),
  now: performance.now.bind(performance),
};

/** Asks the worker, which has Node and the browser. */
const waitingCalls = new Map();
let calls = 0;
const call = (name, given = null) =>
  new Promise((resolve, reject) => {
    const id = ++calls;
    waitingCalls.set(id, { resolve, reject });
    window.__everytest_send(JSON.stringify({ id, name, given }));
  });
const say = (name, given = null) => window.__everytest_send(JSON.stringify({ name, given }));

/** What the worker says: an answer, or news about a request. */
window.__everytest_receive = (text) => {
  const { id, value, error, news } = JSON.parse(text);
  if (news) return hearOf(news);
  const waiting = waitingCalls.get(id);
  waitingCalls.delete(id);
  if (error) waiting?.reject(Object.assign(new CypressError(error.message), error));
  else waiting?.resolve(value);
};

const config = {
  values: {},
  /** What the test that runs changes. */
  now: {},
};
const setting = (name) => (name in config.now ? config.now[name] : config.values[name]);
const isVersion = (major) => config.major >= major;

const applySettings = (settings) => {
  const { retries, tags, env, browser, ...rest } = settings;
  void retries, tags, browser;
  config.now = { ...rest };
  if (env) config.now.env = { ...config.values.env, ...env };
  sizePage();
};

let size = null;
/** What `cy.viewport` asked for, until the next test. */
let chosenSize = null;
const sizePage = () => {
  const [width, height] = chosenSize ?? [setting('viewportWidth'), setting('viewportHeight')];
  if (size?.[0] === width && size?.[1] === height) return;
  size = [width, height];
  if (isBridge) return mail(window.parent, { kind: 'size', size });
  // The tab around it has to be large enough.
  if (width > innerWidth || height > innerHeight) call('resize', { width, height });
  Object.assign(page.frame.style, { width: `${width}px`, height: `${height}px` });
};

const page = {
  frame: null,
  /** Until when the page is on its way, if it is. */
  coming: null,
  /** The listeners of the visit that is on its way. */
  visiting: null,
  /** Is told when the server sends the first visit of a test to another origin. */
  led: null,
  hasVisited: false,
  /** Where the server sent a visit, for the log. */
  redirects: [],
  /** Waits until the page has drawn once more, also when a test has stopped its clock. */
  nextFrame: () => new Promise((resolve) => requestAnimationFrame(resolve)),

  get window() {
    const { contentWindow } = this.frame;
    try {
      void contentWindow.document;
    } catch {
      const other = this.elsewhere ?? 'another origin';
      stop(`The command was expected to run against origin \`${location.origin}\` but the application is at origin \`${other}\`.\n\nThis commonly happens when you have either not navigated to the expected origin or have navigated away unexpectedly.\n\n${isVersion(16) ? `Use \`cy.origin()\` to wrap the commands run on \`${other}\`.` : `Using \`cy.origin()\` to wrap the commands run on \`${other}\` will likely fix this issue.`}\n\n\`cy.origin('${other}', () => {\`\n\`  <commands targeting ${other} go here>\`\n\`})\``);
    }
    return contentWindow;
  },
  get document() {
    return this.window.document;
  },

  /** A new frame has no page, no history and nothing that still runs. */
  renew() {
    this.frame?.remove();
    this.coming = null;
    this.visiting = null;
    this.hasVisited = false;
    this.elsewhere = null;
    this.address = null;
    journal.left();
    bridges.remove();
    const frame = document.createElement('iframe');
    frame.name = 'everytest-page';
    frame.allow = '*';
    frame.__everytest_begin = (win) => this.begin(win);
    frame.addEventListener('load', () => this.loaded());
    size = null;
    this.frame = frame;
    document.body.append(frame);
    sizePage();
  },

  /** Before the first script of a page. */
  begin(win) {
    if (win.location.href === 'about:blank') return;
    win.Cypress = Cypress;
    if (component) share(win);
    this.come();
    journal.loaded(win);
    // Before the page listens, as its window has the focus all along.
    if (!isBridge) win.focus();
    watchErrors(win);
    sayFocus(win);
    win.alert = (text) => void tell('window:alert', text);
    win.confirm = (text) => !tell('window:confirm', text).includes(false);
    win.prompt = () => null;
    win.addEventListener('beforeunload', (event) => {
      tell('window:before:unload', event);
      pageInLog.leaves();
      // Nobody is there to answer the question whether to stay.
      event.stopImmediatePropagation();
      delete event.returnValue;
      this.come();
    });
    win.addEventListener('pagehide', (event) => {
      tell('window:unload', event);
      this.come();
    });
    win.addEventListener('hashchange', (event) => this.moved(win, 'hashchange', event));
    win.addEventListener('popstate', (event) => {
      // Another event tells of what is behind the `#`.
      if (this.address?.split('#')[0] !== win.location.href.split('#')[0]) this.moved(win, 'popstate', event);
    });
    win.addEventListener('submit', (event) => pageInLog.sends(event));
    for (const name of ['pushState', 'replaceState']) {
      const own = win.history[name];
      win.history[name] = function (...given) {
        const result = own.apply(this, given);
        page.moved(win, name, given);
        return result;
      };
    }
    const draw = win.requestAnimationFrame.bind(win);
    // A page that leaves draws no more.
    this.nextFrame = () => new Promise((resolve) => (draw(resolve), pristine.setTimeout(resolve, 200)));
    time.enter(win);
    tell('window:before:load', win);
    this.visiting?.onBeforeLoad?.call(state.context, win);
    this.moved(win, 'page navigation event (before:load)');
  },

  moved(win, by, given) {
    if (this.address === win.location.href) return;
    this.address = win.location.href;
    if (!this.coming) journal.loaded(win);
    tell('url:changed', this.address);
    pageInLog.moves(this.address, by, given);
  },

  /** Goes to where the application wanted to lead the whole tab. */
  sendTo(url) {
    this.come();
    this.frame.src = url;
  },

  /** Commands wait from here on until the page is there. */
  come() {
    if (this.coming) return;
    let arrive;
    const arrival = new Promise((resolve) => (arrive = resolve));
    this.coming = { arrival, arrive, since: pristine.now() };
  },

  loaded() {
    const { coming } = this;
    this.coming = null;
    let win = null;
    try {
      win = this.frame.contentWindow;
      void win.document;
      if (win.location.href === 'about:blank') win = null;
    } catch {
      win = null;
    }
    if (isBridge) this.hasVisited = win !== null;
    if (win) {
      this.moved(win, 'page navigation event (load)');
      pageInLog.isThere();
      tell('window:load', win);
    }
    // What is visited while a page still tells that it is there takes its place in the history.
    if (coming) breathe().then(() => coming.arrive());
    if (!isBridge) bridges.loaded();
  },

  /** Waits for a page that is on its way. */
  async stable() {
    while (this.coming) {
      const { arrival, since } = this.coming;
      const limit = this.visiting?.timeout ?? setting('pageLoadTimeout');
      let timer;
      const late = new Promise((_, reject) => {
        timer = pristine.setTimeout(() => {
          this.coming = null;
          reject(new CypressError(`Timed out after waiting \`${limit}ms\` for your remote page to load.\n\nYour page did not fire its \`load\` event within \`${limit}ms\`.\n\nYou can try increasing the \`pageLoadTimeout\` value in \`${config.values.configFile ?? 'cypress.config.js'}\` to wait longer.\n\nBrowsers will not fire the \`load\` event until all stylesheets and scripts are done downloading.\n\nWhen this \`load\` event occurs, Cypress will continue running commands.`, { isFinal: true }));
        }, limit - (pristine.now() - since));
      });
      try {
        await Promise.race([arrival, late]);
      } finally {
        pristine.clearTimeout(timer);
      }
    }
  },
};

/** Errors that nothing in the page caught. A listener that answers false forgives them. */
const watchErrors = (win) => {
  const judge = (thrown, promise) => {
    if (!state.runnable) return;
    // The test file of a component loads in this page too.
    if (component && !state.interrupt) return void loadErrors.push(thrown);
    const error = fromApplication(thrown, Boolean(promise));
    const isForgiven = () => {
      const { runnable } = state;
      return tell('uncaught:exception', error, runnable, promise).includes(false);
    };
    try {
      if (isForgiven()) return;
    } catch (other) {
      return void state.interrupt?.(fromTest(toError(other), false));
    }
    state.interrupt?.(error);
  };
  win.addEventListener('error', (event) => {
    // A file that did not load is no error of a script.
    if (event.target !== win) return;
    judge(event.error && typeof event.error === 'object' ? event.error : new Error(event.message));
  });
  win.addEventListener('unhandledrejection', (event) => {
    const { reason, promise } = event;
    judge(reason && typeof reason === 'object' && 'message' in reason ? reason : new Error(String(reason)), promise);
  });
};

const fromApplication = (error, isRejection) => {
  const told = `The following error originated from your application code, not from Cypress.${isRejection ? ' It was caused by an unhandled promise rejection.' : ''}\n\n  > ${error.message}\n\nWhen Cypress detects uncaught errors originating from your application it will automatically fail the current test.\n\nThis behavior is configurable, and you can choose to turn this off by listening to the \`uncaught:exception\` event.`;
  const copy = Object.assign(new Error(told), error, { name: error.name ?? 'Error' });
  copy.stack = `${copy.name}: ${told}\n${String(error.stack ?? '').split('\n').filter((line) => /^\s+at /.test(line)).join('\n')}`;
  return copy;
};

const fromTest = (error, isRejection) =>
  reworded(
    error,
    `The following error originated from your test code, not from Cypress.${isRejection ? ' It was caused by an unhandled promise rejection.' : ''}\n\n  > ${error.message}\n\nWhen Cypress detects uncaught errors originating from your test code it will automatically fail the current test.`,
  );

window.addEventListener('error', (event) => {
  const error = event.error && typeof event.error === 'object' ? event.error : new Error(event.message);
  if (state.interrupt) state.interrupt(fromTest(error, false));
  else loadErrors.push(error);
});
window.addEventListener('unhandledrejection', ({ reason }) => {
  const error = toError(reason);
  if (state.interrupt) state.interrupt(fromTest(error, true));
  else loadErrors.push(error);
});
const loadErrors = [];

/** What a test finds, before its first hook. */
const isolate = async (test) => {
  if (journal.beginTry()) return;
  chosenSize = null;
  sizePage();
  state.aliases = new Map();
  requests.forget();
  boxes.restore();
  time.restore();
  Object.keys(root.ctx).forEach((name) => delete root.ctx[name]);
  keyboard.letGo();
  forgetFields();
  mouse.over = null;
  const isShared = settingsOf(test).testIsolation ?? config.values.testIsolation;
  if (isShared === false && page.frame) return void (await call('begin', { keeps: true }));
  if (!component) page.renew();
  localStorage.clear();
  sessionStorage.clear();
  await elsewhereStored({ clear: true });
  await call('begin', { keeps: false });
};

const endOfTest = async (test, errors) => {
  if (errors.length) await showPage(test, errors, setting('screenshotOnRunFailure') !== false);
};
const showPage = async (test, [error], hasPicture) => {
  const missing = error && String(error.message).includes(`Expected to find element: \`${state.missing}\``) ? state.missing : null;
  await call('failed', { titles: test.titlePath(), attempt: test.attempt, view: { missing }, hasPicture }).catch(() => {});
};

// --- commands about the page ---

/** What an address without a host belongs to: in `cy.origin` its origin, whatever the config says. */
const baseOf = () => (isBridge ? location.origin : config.values.baseUrl);
const address = (url) => {
  const baseUrl = baseOf();
  // Without a `baseUrl` it is a file of the project.
  return new URL(url, baseUrl ? `${baseUrl.replace(/\/$/, '')}${/^[/?#]/.test(url) ? '' : '/'}` : config.files.origin);
};
const isFile = (url) => new URL(url).origin === config.files?.origin;
/** `/a` with `http://host/sub` is `http://host/sub/a`, as Cypress joins them. */
const joined = (url) => {
  const baseUrl = baseOf();
  if (!baseUrl || /^[a-z][a-z\d+.-]*:/i.test(url) || url.startsWith('//')) return address(url);
  return new URL(url === '' ? baseUrl : `${baseUrl.replace(/\/+$/, '')}/${url.replace(/^\/+/, '')}`);
};

/** The query with more in it. As in Cypress a space becomes %20. */
const queried = (url, more) => {
  const kept = [...url.searchParams].filter(([name]) => !(name in more));
  return [...kept, ...Object.entries(more)].map(([name, value]) => `${encodeURIComponent(name)}=${encodeURIComponent(value)}`).join('&');
};

const LOAD_FAILED = (url, why) => `\`cy.visit()\` failed trying to load:\n\n${url}\n\n${why}`;

parent('visit', async function (url, options = {}) {
  if (url && typeof url === 'object') {
    options = url;
    ({ url } = options);
  }
  if (typeof url !== 'string') stop('`cy.visit()` must be called with a `url` or an `options` object containing a `url` as its 1st argument');
  const { method = 'GET', failOnStatusCode = true, qs, body, headers, auth } = options;
  if (!['GET', 'POST'].includes(method)) stop(`\`cy.visit()\` was called with an invalid method: \`${method}\`. Method can only be \`GET\` or \`POST\`.`);
  this.limit = Infinity;
  const target = joined(url);
  if (qs) target.search = queried(target, qs);
  if (target.username) {
    options = { ...options, auth: auth ?? { username: decodeURIComponent(target.username), password: decodeURIComponent(target.password) } };
    target.username = target.password = '';
  }
  const isFirst = !page.hasVisited && !isBridge;
  /** The tests go on from this one, in a page of that origin. */
  const goOnAt = (origin) => call('move', { origin, test: state.test.index, attempt: state.test.attempt ?? 0, ...resumed.list() });
  const { leads } = resumed.known;
  if ((isFirst && leads[target.href]) || target.origin !== location.origin) {
    if (page.hasVisited && !isVersion(12)) {
      stop(`\`cy.visit()\` failed because you are attempting to visit a URL from a different origin.\n\nYou likely need to use \`cy.origin()\`.\n\nThe new URL is considered a different origin because the following parts of the URL are different:\n\n  > ${differing(target)}\n\nYou may only \`cy.visit()\` same-origin URLs within a single test.\n\nThe previous URL you visited was:\n\n  > '${location.origin}'\n\nYou're attempting to visit this URL:\n\n  > '${target.origin}'`);
    }
    if (page.hasVisited || isBridge) {
      // The commands behind it stay here, and those about the page have to say so.
      await call('visitWith', { url: target.href, method, headers, body, auth: options.auth });
      page.come();
      page.frame.src = target.href;
      await page.stable();
      this.keeps = null;
      return null;
    }
    if (leads[target.href] !== location.origin) {
      await goOnAt(leads[target.href] ?? target.origin);
      return new Promise(() => {});
    }
  }
  const win = isAppHere() ? page.window : null;
  const timeout = options.timeout ?? setting('pageLoadTimeout');
  const now = win?.location.href ?? 'about:blank';
  page.visiting = { onBeforeLoad: options.onBeforeLoad, timeout };
  page.redirects = [];
  let isLoaded = false;
  try {
    if (target.hash && now !== 'about:blank' && now.split('#')[0] === target.href.split('#')[0] && page.hasVisited) {
      win.location.hash = target.hash;
      page.moved(win);
    } else {
      if (page.hasVisited) await requests.arrive();
      await call('visitWith', { url: target.href, method, headers, body, auth: options.auth, isFirst });
      let isLed = false;
      // The server sent the first visit to another origin, where the tests belong then.
      page.led = async (origin) => {
        isLed = true;
        leads[target.href] = origin;
        await goOnAt(origin);
      };
      // A new frame has an empty page, which is left too.
      if (!page.hasVisited && !isBridge) for (const event of ['window:before:unload', 'window:unload']) tell(event, new Event(event.split(':').slice(1).join('')));
      page.come();
      if (now === target.href) win.location.reload();
      else if (win && page.hasVisited) win.location.href = target.href;
      else page.frame.src = target.href;
      await page.stable();
      if (isLed) return new Promise(() => {});
      isLoaded = true;
      await checkLoaded(target.href, url, failOnStatusCode);
      if (!isAppHere()) {
        page.hasVisited = true;
        this.keeps = null;
        return null;
      }
    }
  } finally {
    page.visiting = null;
    page.led = null;
  }
  page.hasVisited = true;
  const { href } = page.window.location;
  const wasLed = page.redirects.length > 0;
  tellLater(this, {
    address: target.href,
    ...(isLoaded && { visit: { 'Resolved Url': href, ...(wasLed && { 'Original Url': target.href }), Redirects: page.redirects, 'Cookies Set': [] } }),
    ...(wasLed && { words: `${url} -> ${page.redirects.join(' -> ')}` }),
  });
  options.onLoad?.call(state.context, page.window);
  this.keeps = page.window;
  return page.window;
});

const differing = (target) => {
  const parts = [['protocol', 'scheme'], ['hostname', 'hostname'], ['port', 'port']];
  return parts.filter(([name]) => target[name] !== location[name]).map(([, word]) => word).join(', ');
};

/** Whether the page that came is one, and the one that was asked for. */
const checkLoaded = async (url, given, failOnStatusCode) => {
  let win;
  try {
    win = page.frame.contentWindow;
    void win.document.contentType;
  } catch {
    win = null;
  }
  if (!win) {
    if (page.elsewhere) return;
    const why = await call('whyNot', { url }).catch(() => null);
    if (why === null) return;
    stop(LOAD_FAILED(url, `We attempted to make an http request to this URL but the request failed without a response.\n\nWe received this error at the network level:\n\n  > ${why}\n\nCommon situations why this would fail:\n  - you don't have internet access\n  - you forgot to run / boot your web server\n  - your web server isn't accessible\n  - you have weird network configuration settings on your computer`));
  }
  const [{ responseStatus: status = 200 } = {}] = win.performance.getEntriesByType('navigation');
  // A file is called what the test called it.
  const asked = isFile(url) ? given : url;
  if (isFile(url) && failOnStatusCode && status === 404) {
    stop(LOAD_FAILED(asked, `We failed looking for this file at the path:\n\n${config.files.shown}${decodeURIComponent(new URL(url).pathname)}\n\nThe internal Cypress web server responded with:\n\n  > 404: Not Found`));
  }
  if (failOnStatusCode && status >= 400) {
    stop(LOAD_FAILED(url, `The response we received from your web server was:\n\n  > ${status}: ${STATUS_TEXTS[status] ?? ''}\n\nThis was considered a failure because the status code was not \`2xx\`.\n\nIf you do not want status codes to cause failures pass the option: \`failOnStatusCode: false\``));
  }
  const { contentType } = win.document;
  if (!/html|xml/.test(contentType)) {
    stop(LOAD_FAILED(asked, `The \`content-type\` of the response we received from ${isFile(url) ? 'this local file' : 'your web server'} was:\n\n  > \`${contentType}\`\n\nThis was considered a failure because responses must have \`content-type: 'text/html'\`\n\nHowever, you can likely use \`cy.request()\` instead of \`cy.visit()\`.\n\n\`cy.request()\` will automatically get and set cookies and enable you to parse responses.`));
  }
};

const STATUS_TEXTS = { 200: 'OK', 201: 'Created', 202: 'Accepted', 204: 'No Content', 301: 'Moved Permanently', 302: 'Found', 304: 'Not Modified', 400: 'Bad Request', 401: 'Unauthorized', 403: 'Forbidden', 404: 'Not Found', 405: 'Method Not Allowed', 409: 'Conflict', 410: 'Gone', 418: "I'm a Teapot", 422: 'Unprocessable Entity', 429: 'Too Many Requests', 500: 'Internal Server Error', 501: 'Not Implemented', 502: 'Bad Gateway', 503: 'Service Unavailable', 504: 'Gateway Timeout' };

parent('reload', async function (forced, options) {
  if (forced && typeof forced === 'object') [forced, options] = [false, forced];
  if (forced !== undefined && typeof forced !== 'boolean') stop('`cy.reload()` can only accept a boolean or `options` as its arguments.');
  this.limit = Infinity;
  page.come();
  page.window.location.reload();
  if (options?.timeout) page.visiting = { timeout: options.timeout };
  await page.stable();
  page.visiting = null;
  this.keeps = page.window;
  return page.window;
});

parent('go', async function (where) {
  const steps = where === 'back' ? -1 : where === 'forward' ? 1 : where;
  if (typeof steps === 'string') stop(`\`cy.go()\` accepts either \`forward\` or \`back\`. You passed: \`${where}\``);
  if (!Number.isInteger(steps) || !steps) stop(`\`cy.go()\` accepts only a string or number argument${steps === 0 ? '. The number provided was: `0`' : ''}`);
  this.limit = Infinity;
  const win = page.window;
  win.history.go(steps);
  // It takes a moment until a page begins to leave, and some steps stay in the page.
  await new Promise((resolve) => {
    win.addEventListener('popstate', resolve, { once: true });
    win.addEventListener('beforeunload', resolve, { once: true, capture: true });
    pristine.setTimeout(resolve, 100);
  });
  await page.stable();
  this.keeps = page.window;
  return page.window;
});

const PHONES = {
  'macbook-16': [1536, 960], 'macbook-15': [1440, 900], 'macbook-13': [1280, 800], 'macbook-11': [1366, 768], 'ipad-2': [768, 1024], 'ipad-mini': [768, 1024],
  'iphone-xr': [414, 896], 'iphone-x': [375, 812], 'iphone-6+': [414, 736], 'iphone-se2': [375, 667], 'iphone-8': [375, 667], 'iphone-7': [375, 667], 'iphone-6': [375, 667], 'iphone-5': [320, 568], 'iphone-4': [320, 480], 'iphone-3': [320, 480],
  'samsung-s10': [360, 760], 'samsung-note9': [414, 846],
};
parent('viewport', async function (width, height) {
  if (typeof width === 'string') {
    const known = PHONES[width];
    if (!known) stop(`\`cy.viewport()\` could not find a preset for: \`${width}\`. Available presets are: ${Object.keys(PHONES).join(', ')}`);
    if (height !== undefined && !['landscape', 'portrait'].includes(height)) stop(`\`cy.viewport()\` can only accept \`landscape\` or \`portrait\` as valid orientations. Your orientation was: \`${height}\``);
    [width, height] = height === 'landscape' ? known.toReversed() : known;
  }
  if (typeof width !== 'number' || typeof height !== 'number' || Number.isNaN(width + height)) stop('`cy.viewport()` can only accept a string preset or a `width` and `height` as numbers.');
  if (width < 0 || height < 0) stop('`cy.viewport()` `width` and `height` must be at least 0px.');
  chosenSize = [width, height];
  tellLater(this, { size: { Width: width, Height: height } });
  sizePage();
  tell('viewport:changed', { viewportWidth: width, viewportHeight: height });
  this.keeps = null;
  return null;
});

query('window', () => () => page.window);
query('document', () => () => page.document);
query('title', () => () => page.document.title);
query('url', (options = {}) => () => (options.decode ? decodeURIComponent(page.window.location.href) : page.window.location.href));
query('hash', () => () => page.window.location.hash);
query('location', (name) => () => {
  const { location: at } = page.window;
  const { hash, host, hostname, href, origin, pathname, port, protocol, search } = at;
  const parts = { hash, host, hostname, href, origin, pathname, port, protocol, search };
  if (isVersion(15)) parts.searchParams = new URL(href).searchParams;
  else {
    const superDomain = siteOf(hostname);
    Object.assign(parts, { auth: '', authObj: undefined, superDomain, superDomainOrigin: `${protocol}//${superDomain}${port && `:${port}`}`, toString: () => href });
  }
  if (name === undefined || typeof name === 'object') return parts;
  if (!(name in parts)) stop(`Location object does not have key: \`${name}\``);
  return parts[name];
});
