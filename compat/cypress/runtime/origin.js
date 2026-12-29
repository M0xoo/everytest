// Pages of another origin. This page may not look into them, so a frame of that origin does it: the bridge, which has a runtime of
// its own and runs what `cy.origin` is given. It asks this page for what only the frame's owner can do.

const mail = (to, about) => to.postMessage({ everytest: about }, '*');
const isAppHere = () => {
  try {
    return page.frame.contentWindow.location.href !== 'about:blank';
  } catch {
    return false;
  }
};

/** A small frame of ours at another origin. */
const frameAt = (origin, name) => {
  const frame = document.createElement('iframe');
  // It has to be seen a little, or the browser gives it no turns to draw.
  frame.style.cssText = 'width:1px;height:1px;z-index:-1';
  frame.src = `${origin}/__everytest/${name}`;
  document.body.append(frame);
  return frame;
};
const answers = new Map();
let asked = 0;
/** Sends something to a frame, and waits for what it says. */
const askFrame = (frame, about) =>
  new Promise((resolve) => {
    const id = ++asked;
    answers.set(id, { from: frame, resolve });
    mail(frame.contentWindow, { ...about, id });
  });

const NOT_KNOWN_HERE = '\n\nVariables must either be defined within the `cy.origin()` command or passed in using the args option.\n\nUsing `require()` or `import()` within the `cy.origin()` callback is not supported. Use `Cypress.require()` to include dependencies instead, but note that it currently requires enabling the `experimentalOriginDependencies` flag.';
const NOT_COPIED = '`cy.origin()` could not serialize the subject due to one of its properties not being supported by the structured clone algorithm.\n\nTo properly serialize this subject, remove or serialize any unsupported properties.';
/** What stands for a subject that stayed at the other origin: it fails when a test looks at it. */
const leftThere = () =>
  new Proxy({}, {
    get(_, name) {
      if (typeof name === 'symbol' || ['then', 'jquery', 'nodeType', 'window', 'length'].includes(name)) return undefined;
      return stop(NOT_COPIED);
    },
  });

/** The bridges of the test that runs, by origin. */
const bridges = {
  open: new Map(),
  /** The one that commands run in. */
  busy: null,

  async at(origin) {
    if (!this.open.has(origin)) {
      const frame = frameAt(origin, 'bridge');
      const isReady = new Promise((resolve) => answers.set(frame, { from: frame, resolve }));
      this.open.set(origin, frame);
      const isLate = Symbol('late');
      if ((await Promise.race([isReady, new Promise((resolve) => pristine.setTimeout(resolve, 30000, isLate))])) === isLate) {
        stop(`\`cy.origin()\` failed: EveryTest could not open a page of its own at \`${origin}\`.`);
      }
    }
    return this.open.get(origin);
  },
  loaded() {
    if (this.busy) mail(this.busy.contentWindow, { kind: 'loaded' });
  },
  remove() {
    for (const frame of this.open.values()) {
      frame.remove();
      answers.delete(frame);
    }
    this.open.clear();
    this.busy = null;
  },
};

/** What other origins have stored. The tests cannot reach it from here. */
const elsewhereStored = async (change = {}) => {
  const others = await call('origins');
  const found = await Promise.all(
    [...new Set([...others, ...Object.keys(change.write ?? {})])]
      .filter((origin) => origin !== location.origin)
      .map(async (origin) => {
        const frame = frameAt(origin, 'storage');
        await new Promise((resolve) => answers.set(frame, { from: frame, resolve }));
        const stored = await askFrame(frame, { ...change, write: change.write?.[origin] });
        answers.delete(frame);
        frame.remove();
        return [origin, stored];
      }),
  );
  return Object.fromEntries(found);
};

if (!isBridge) {
  window.addEventListener('message', async ({ data, source }) => {
    const about = data?.everytest;
    if (!about) return;
    const from = [...document.querySelectorAll('iframe')].find((frame) => frame !== page.frame && frame.contentWindow === source);
    // The application may write to us too, but has nothing to say here.
    if (!from) return;
    if (about.kind === 'ready') answers.get(from)?.resolve();
    else if (about.kind === 'done' && answers.get(about.id)?.from === from) {
      answers.get(about.id).resolve(about);
      answers.delete(about.id);
    } else if (about.kind === 'go') {
      page.come();
      page.frame.src = about.url;
    } else if (about.kind === 'size') {
      Object.assign(config.now, { viewportWidth: about.size[0], viewportHeight: about.size[1] });
      sizePage(about.size);
    }
  });
}

const originAsked = (where) => {
  if (typeof where !== 'string') stop(`\`cy.origin()\` requires the first argument to be a string. You passed: \`${describeSubject(where)}\``);
  let url;
  try {
    url = new URL(/^https?:\/\//.test(where) ? where : `https://${where}`);
  } catch {
    stop(`\`cy.origin()\` requires the first argument to be a valid origin. You passed: \`${where}\``);
  }
  return url;
};
const siteOf = (hostname) => hostname.split('.').slice(-2).join('.');

parent('origin', async function (where, ...given) {
  this.limit = Infinity;
  const fn = given.pop();
  const [options = {}] = given;
  if (isBridge) stop('`cy.origin()` use is not currently supported in the `cy.origin()` callback, but is planned for a future release. Please 👍 the following issue and leave a comment with your use-case:');
  const url = originAsked(where);
  if (typeof fn !== 'function') stop(`\`cy.origin()\` requires the last argument to be a function. You passed: \`${describeSubject(fn)}\``);
  const unknown = Object.keys(options).find((name) => name !== 'args');
  if (unknown) stop(`\`cy.origin()\` was given an option that it does not have: \`${unknown}\`.`);
  if (url.origin === location.origin) {
    stop(`\`cy.origin()\` requires the first argument to be a different ${isVersion(14) ? 'origin' : 'domain'} than top. You passed \`${where}\` to the origin command, while top is at \`${location.origin}\`.\n\nEither the intended page was not visited prior to running the cy.origin block or the cy.origin block may not be needed at all.`);
  }
  await page.stable();
  // Up to 13 a site is meant with everything below it.
  const isSame = !isVersion(14) && page.elsewhere && siteOf(new URL(page.elsewhere).hostname) === siteOf(url.hostname);
  const text = fn.toString();
  const wanted = [...text.matchAll(/Cypress\.require\(\s*(['"`])(.+?)\1\s*\)/g)].map(([, , name]) => name);
  if (wanted.length && !setting('experimentalOriginDependencies')) stop('Using `Cypress.require()` requires enabling the `experimentalOriginDependencies` flag.');
  const files = await call('requireFor', { names: [...new Set(wanted)] });
  const bridge = await bridges.at(isSame ? page.elsewhere : url.origin);
  let answer;
  bridges.busy = bridge;
  try {
    answer = await askFrame(bridge, {
      kind: 'run', text, files, args: options.args, settings: config.now, values: { env: config.values.env, expose: config.values.expose }, test: { title: state.test.title, titles: state.test.titlePath(), attempt: state.test.attempt ?? 0 },
    });
  } catch (error) {
    if (error.name !== 'DataCloneError') throw error;
    throw Object.assign(new Error(`${error.message}\n\nThis is likely because the arguments specified are not serializable. Note that functions and DOM objects cannot be serialized.`), { name: error.name });
  } finally {
    bridges.busy = null;
  }
  const { settings, values, error, value, isLeft } = answer;
  config.now = settings;
  Object.assign(config.values, Object.fromEntries(Object.entries(values).filter(([, one]) => one)));
  page.address = null;
  if (error) throw Object.assign(new CypressError(error.message), { name: error.name, stack: error.stack, isMissing: error.isMissing });
  this.keeps = isLeft ? leftThere() : value;
});

// --- in the bridge ---

/** What `Cypress.require` finds, each loaded when it is asked for. */
const requirable = new Map();

const enterBridge = () => {
  page.frame = {
    style: {},
    getBoundingClientRect: () => ({ left: 0, top: 0 }),
    get contentWindow() {
      return window.parent.frames['everytest-page'];
    },
    set src(url) {
      mail(window.parent, { kind: 'go', url });
    },
  };
  // The application begins in the frame next to this one.
  window.__everytest_begin_here = (win) => page.begin(win);
  const load = window.__everytest_load;
  window.__everytest_load = (modules, entry) => {
    const { name } = document.currentScript.dataset;
    let kept;
    requirable.set(name, () => (kept ??= { exports: load(modules, entry) }).exports);
  };
  Cypress.require = (name) => {
    if (!requirable.has(name)) stop(`\`Cypress.require('${name}')\` has to be written inside the \`cy.origin()\` callback, with the name as plain text.`);
    return requirable.get(name)();
  };

  const runHere = async ({ id, text, files, args, settings, values, test }) => {
    Object.assign(config.values, values);
    config.now = settings;
    for (const [name, script] of Object.entries(files)) {
      if (requirable.has(name)) continue;
      await new Promise((resolve, reject) => {
        const element = Object.assign(document.createElement('script'), { src: `/__everytest/${script}`, onload: resolve, onerror: reject });
        element.dataset.name = name;
        document.head.append(element);
      });
    }
    // A page that was there before this bridge has not been met yet.
    if (isAppHere() && page.frame.contentWindow.Cypress !== Cypress) {
      page.begin(page.frame.contentWindow);
      if (page.document.readyState === 'complete') page.loaded();
    }
    page.hasVisited = isAppHere();
    // The page that has left since then arrived elsewhere.
    page.coming = null;
    let value;
    const suite = new Suite(test.titles.at(-2) ?? '', root);
    const runnable = new Runnable(test.title, () => {
      const fn = (0, eval)(`(${text})`);
      cy.wrap(undefined, { log: false }).then(() => fn(args)).then((last) => {
        value = last;
      });
    }, suite, 'test');
    Object.assign(runnable, { attempt: test.attempt, index: 0, titlePath: () => test.titles });
    state.test = runnable;
    const error = await run(runnable, {});
    const said = { kind: 'done', id, settings: config.now, values: { env: config.values.env, expose: config.values.expose } };
    if (error) {
      const message = (error.name === 'ReferenceError' ? `${error.message}${NOT_KNOWN_HERE}` : String(error.message)).replace('`cy.then()` failed because you are mixing up', '`cy.origin()` failed because you are mixing up');
      return mail(window.parent, { ...said, error: { name: error.name, message, stack: String(error.stack ?? ''), isMissing: error.isMissing } });
    }
    try {
      mail(window.parent, { ...said, value });
    } catch {
      mail(window.parent, { ...said, isLeft: true });
    }
  };
  window.addEventListener('message', ({ data, source }) => {
    const about = data?.everytest;
    if (!about || source !== window.parent) return;
    if (about.kind === 'loaded') page.loaded();
    else if (about.kind === 'run') {
      runHere(about).catch((error) => mail(window.parent, { kind: 'done', id: about.id, settings: config.now, values: {}, error: { name: error.name ?? 'Error', message: String(error.message ?? 'a script could not be loaded'), stack: String(error.stack ?? '') } }));
    }
  });
  mail(window.parent, { kind: 'ready' });
};
