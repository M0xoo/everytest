// `Cypress`, and what `cy` has besides commands.

const configured = (values) => {
  const fixed = Object.keys(values).find((name) => FIXED.includes(name));
  if (fixed) {
    throw new Error(`CypressError: \`Cypress.config()\` can never override \`${fixed}\` because it is a read-only configuration option.`);
  }
  Object.assign(config.values, values);
  Object.assign(config.now, values);
  if ('viewportWidth' in values || 'viewportHeight' in values) chosenSize = null;
  sizePage();
  return config.values;
};
const FIXED = [
  'arch', 'browser', 'browsers', 'chromeWebSecurity', 'clientCertificates', 'component', 'cypressBinaryRoot', 'devServerPublicPathRoute', 'downloadsFolder', 'e2e', 'excludeSpecPattern', 'experimentalInteractiveRunEvents', 'experimentalRunAllSpecs', 'fileServerFolder', 'fixturesFolder', 'hosts',
  'modifyObstructiveCode', 'nodeVersion', 'numTestsKeptInMemory', 'platform', 'port', 'projectId', 'projectRoot', 'reporter', 'reporterOptions', 'screenshotsFolder', 'slowTestThreshold', 'specPattern', 'supportFile', 'supportFolder', 'trashAssetsBeforeRuns', 'userAgent', 'version', 'video', 'videoCompression', 'videosFolder', 'watchForFileChanges',
];

/** Reads or changes one of the maps that `Cypress.env` and the like give. */
const mapped = (read) =>
  function (name, value) {
    const values = read();
    if (name === undefined) return values;
    if (typeof name === 'object') return Object.assign(values, name);
    if (arguments.length === 1) return values[name];
    values[name] = value;
    return value;
  };

const Commands = {
  add(name, options, fn) {
    if (typeof options === 'function') [options, fn] = [{}, options];
    if (commands.get(name)?.isOwn) stop(`\`Cypress.Commands.add()\` is used to create new commands, but \`${name}\` is an existing Cypress command.\n\nPlease use \`Cypress.Commands.overwrite()\` if you would like to overwrite an existing command.\n`);
    if (name in cy && !commands.has(name)) stop(`\`Cypress.Commands.add()\` cannot create a new command named \`${name}\` because that name is reserved internally by Cypress.`);
    const { prevSubject = false } = options ?? {};
    define(name, { subject: prevSubject, run: fn, looksOnce: true, passesOn: true });
  },
  addAll(options, all) {
    if (all === undefined) [options, all] = [{}, options];
    for (const [name, fn] of Object.entries(all)) this.add(name, options, fn);
  },
  overwrite(name, fn) {
    const old = commands.get(name);
    if (!old) stop(`Cannot overwite command for: \`${name}\`. An existing command does not exist by that name.`);
    if (old.isQuery) stop(`Cannot overwite the \`${name}\` query. Queries can only be overwritten with \`Cypress.Commands.overwriteQuery()\`.`);
    if (old.check) stop(`\`${name}\` is a reserved command and cannot be overwritten.`);
    define(name, {
      ...old,
      isOwn: false,
      isOverwritten: true,
      run(...given) {
        const command = state.running.at(-1);
        const original = (...args) => {
          if (old.subject !== false && args[0] !== command.subject) {
            const [other] = args;
            command.subject = other;
            command.ask = () => other;
          }
          const result = old.run.apply(old.isOwn ? command : state.context, args);
          if (!old.isOwn) return result;
          // What it would have given goes on through the hands of the new one.
          const take = (value) => {
            if (command.keepsChain) return value;
            const { keeps } = command;
            command.keeps = undefined;
            return keeps === undefined ? value : keeps;
          };
          return Bluebird.resolve(result).then(take);
        };
        return fn.call(state.context, original, ...given);
      },
    });
  },
  addQuery(name, fn) {
    if (commands.get(name)?.isOwn) stop(`\`Cypress.Commands.addQuery()\` is used to create new queries, but \`${name}\` is an existing Cypress command or query.\n\nPlease use \`Cypress.Commands.overwriteQuery()\` if you would like to overwrite an existing query.\n`);
    define(name, { isQuery: true, subject: 'optional', run: fn });
  },
  overwriteQuery(name, fn) {
    const old = commands.get(name);
    if (!old?.isQuery) stop(`Cannot overwite the \`${name}\` ${old ? 'command. Commands can only be overwritten with `Cypress.Commands.overwrite()`.' : 'query. An existing query does not exist by that name.'}`);
    define(name, {
      ...old,
      isOwn: false,
      run(...args) {
        return fn.call(this, old.run, ...args);
      },
    });
  },
};

/** An entry of the log, as plugins fill it. Nobody sees it here. */
const logged = (options = {}) => {
  const values = { state: 'pending', ...options };
  const log = {
    get: (name) => (name ? values[name] : values),
    set(name, value) {
      Object.assign(values, typeof name === 'object' ? name : { [name]: value });
      tell('log:changed', values, log);
      return log;
    },
    snapshot: () => log,
    error: (error) => log.set({ state: 'failed', error }),
    end: () => log.set('state', 'passed'),
    finish: () => log.end(),
    endGroup: () => log,
    merge: () => log,
    toJSON: () => values,
    attributes: values,
  };
  tell('log:added', values, log);
  return log;
};

const COMPARED = ['name', 'family', 'channel', 'version', 'majorVersion', 'isHeaded', 'isHeadless'];
const isBrowser = (wanted) => {
  const { browser } = config;
  const fits = (one) => {
    if (typeof one === 'string') {
      const isNot = one.startsWith('!');
      const [name, channel] = one.replace('!', '').split(':');
      return (browser.name === name && (!channel || browser.channel === channel)) !== isNot;
    }
    return Object.entries(one).every(([key, value]) => !COMPARED.includes(key) || browser[key] === value);
  };
  if (!Array.isArray(wanted)) return fits(wanted);
  const [forbidden, allowed] = [wanted.filter((one) => typeof one === 'string' && one.startsWith('!')), wanted.filter((one) => typeof one !== 'string' || !one.startsWith('!'))];
  return forbidden.every(fits) && (!allowed.length || allowed.some(fits));
};

const STATE = {
  window: () => page.window,
  document: () => page.document,
  runnable: () => state.runnable,
  test: () => state.test,
  ctx: () => state.context,
  aliases: () => Object.fromEntries(state.aliases),
  current: () => state.current,
  withinSubject: () => state.within?.() ?? null,
  withinSubjectChain: () => (state.within ? [undefined, state.within] : undefined),
  $autIframe: () => $(page.frame),
  isStable: () => !page.coming,
  promise: () => null,
  duringUserTestExecution: () => Boolean(state.runnable),
};
const stateOf = (name, value) => {
  if (value !== undefined) return (state.extra[name] = value);
  if (name === undefined) return { ...state.extra, ...Object.fromEntries(Object.entries(STATE).map(([key, read]) => [key, read()])) };
  return name in state.extra ? state.extra[name] : STATE[name]?.();
};

const dom = {
  isAttached: (value) => isElements(value) && $(value).toArray().every(isAttached),
  isDetached: (value) => !dom.isAttached(value),
  isDom: (value) => isElements(value) || isDocument(value) || isWindow(value),
  isDocument, isWindow, isJquery: isJQuery, isJQuery, isElement: isElements,
  isType: (value, type) => [type].flat().includes($(value)[0].type),
  isInputType: (value, type) => dom.isType(value, type),
  isSelector: (value, selector) => $(value).is(selector),
  isUndefinedOrHTMLBodyDoc: (value) => !value?.[0] || ['body', 'html'].includes(nameOf(value[0])),
  getActiveElByDocument: (value) => value[0].ownerDocument.activeElement,
  getElementAtPointFromViewport: (doc, x, y) => doc.elementFromPoint(x, y),
  // Up to 15 the first of several decides.
  isHidden: (value) => $(value).toArray().slice(0, isModern() ? undefined : 1).some((element) => Boolean(whyHidden(element))),
  isVisible: (value) => !dom.isHidden(value),
  isStrictlyHidden: (value) => dom.isHidden(value),
  isFocusable: (value) => $(value).toArray().every(isFocusable),
  isFocused: (value) => isFocused($(value)),
  isInputElement: (value) => nameOf($(value)[0]) === 'input',
  isTextLike: (value) => isTextField($(value)[0]) || $(value)[0].isContentEditable,
  isScrollable: (value) => isScrollable($(value)[0]),
  isDescendent: (outer, inner) => $(outer)[0].contains($(inner)[0]),
  wrap: (value) => $(value),
  unwrap: (value) => (isJQuery(value) ? value.toArray() : value),
  query: (selector, context) => $(selector, context ?? page.document),
  stringify: (value) => describeElements(value),
  getElements: (value) => (value.length === 1 ? value[0] : value.toArray()),
  getContainsSelector: (text, filter) => containsSelector(text, filter),
  getFirstDeepestElement: (value) => $(deepest($(value).toArray())),
  getWindowByElement: (element) => element.ownerDocument.defaultView,
  getHostContenteditable: (element) => editableHost(element) ?? element,
  getFirstFocusableEl(value) {
    for (let [one] = $(value); one; one = parentOf(one)) if (isFocusable(one)) return $(one);
    return $(page.document.body);
  },
  getElementCoordinatesByPosition(value, place) {
    const [element] = $(value);
    const { x, y } = pointIn(element, place);
    const { left, top, width, height } = element.getBoundingClientRect();
    const win = element.ownerDocument.defaultView;
    return { width, height, fromElViewport: { top, left, right: left + width, bottom: top + height, x, y, doc: win.document }, fromElWindow: { top: top + win.scrollY, left: left + win.scrollX, x: x + win.scrollX, y: y + win.scrollY }, fromAutWindow: { x: x + win.scrollX, y: y + win.scrollY } };
  },
};

const { major } = window.__everytest_given;
const NOT_HERE = (what) => () => missing(what);

const Cypress = {
  $: Object.assign(
    function (selector, context) {
      return $(selector, context ?? (typeof selector === 'string' && !/^\s*</.test(selector) && page.frame ? page.document : undefined));
    },
    $,
  ),
  _: lodash,
  Promise: Bluebird,
  minimatch,
  sinon,
  Buffer: bufferLibrary.Buffer,
  Blob: blobs(),
  dom,
  cy,
  Commands,
  Command,
  Chainer,
  Log: { create: () => logged },
  log: logged,
  isCy: (value) => value === cy || value instanceof Chainer,
  isBrowser,
  isChainer: (value) => value instanceof Chainer,
  config(name, value) {
    if (name === undefined) return { ...config.values, ...config.now };
    if (typeof name === 'object') return configured(name);
    if (arguments.length === 1) return setting(name);
    return configured({ [name]: value });
  },
  env(...given) {
    if (isVersion(16)) stop('`Cypress.env()` was removed in Cypress version 16.0.0.\n\nUse `cy.env()` for values that should stay private, and `Cypress.expose()` for those the browser may know.');
    return mapped(() => config.now.env ?? config.values.env).apply(this, given);
  },
  state: stateOf,
  automation: (name, given) => Bluebird.resolve(call('automation', { name, given })),
  backend: NOT_HERE('Cypress.backend()'),
  stop() {
    say('stop');
    root.isStopped = true;
  },
  mocha: { getRunner: () => ({ on() {}, suite: root, stop: () => (root.isStopped = true) }), getRootSuite: () => root },
  Cookies: {
    debug() {},
    defaults: () => stop('`Cypress.Cookies.defaults()` was removed in Cypress version 12.0.0. Use `cy.session()` to preserve session details between tests.'),
    preserveOnce: () => stop('`Cypress.Cookies.preserveOnce()` was removed in Cypress version 12.0.0. Use `cy.session()` to preserve session details between tests.'),
  },
  Keyboard: {
    defaults({ keystrokeDelay }) {
      if (typeof keystrokeDelay !== 'number' || keystrokeDelay < 0) stop(`\`Cypress.Keyboard.defaults()\` \`keystrokeDelay\` option must be 0 (zero) or a positive number. You passed: \`${keystrokeDelay}\``);
      keyboard.delay = keystrokeDelay;
      return { keystrokeDelay };
    },
    Keys: { DOWN: 'ArrowDown', LEFT: 'ArrowLeft', RIGHT: 'ArrowRight', UP: 'ArrowUp', END: 'End', HOME: 'Home', PAGEDOWN: 'PageDown', PAGEUP: 'PageUp', ENTER: 'Enter', TAB: 'Tab', BACKSPACE: 'Backspace', SPACE: 'Space', DELETE: 'Delete', INSERT: 'Insert', ESC: 'Escape' },
  },
  Screenshot: { defaults: (values) => Object.assign(pictureDefaults, values) },
  ...(major >= 15 && { ElementSelector: { defaults() {} } }),
  SelectorPlayground: { defaults() {}, getSelector: NOT_HERE('Cypress.SelectorPlayground.getSelector()') },
  session: {
    clearAllSavedSessions: () => {
      sessions.clear();
      return Bluebird.resolve(call('sharedSession', { clear: true }));
    },
    clearCurrentSessionData: () => {
      localStorage.clear();
      sessionStorage.clear();
      return Bluebird.resolve(call('clearCookies', {}));
    },
    getCurrentSessionData: () => Bluebird.resolve(kept()),
    getSession: (id) => Bluebird.resolve(sessions.has(id) ? { id, ...sessions.get(id) } : Promise.reject(new Error(`No session is defined with the name ${id}`))),
  },
  ensure: {
    isAttached: (subject, name) => checkAttached({ name, before: state.current }, subject),
    isElement: (subject, name) => checkSubject({ name, definition: { subject: 'element' }, before: state.current }, subject),
    isWindow: (subject, name) => checkSubject({ name, definition: { subject: 'window' }, before: state.current }, subject),
    isDocument: (subject, name) => checkSubject({ name, definition: { subject: 'document' }, before: state.current }, subject),
    isType: (subject, kinds, name) => checkSubject({ name, definition: { subject: kinds }, before: state.current }, subject),
    isVisible: (subject, name) => $(subject).toArray().forEach((element) => whyHidden(element) && stop(failure({ name }, `this element is not visible:\n\n\`${shortHtml(element)}\`\n\n${hiddenBecause(element)}`))),
    isNotDisabled: (subject, name) => $(subject).toArray().forEach((element) => isDisabled(element) && stop(failure({ name }, `this element is \`disabled\`:\n\n\`${shortHtml(element)}\``))),
    isScrollable: (subject, name) => isScrollable($(subject)[0]) || stop(`\`cy.${name}()\` failed because this element is not scrollable`),
    commandCanCommunicateWithAUT: () => true,
  },
  require: () => stop('`Cypress.require()` can only be used inside the `cy.origin()` callback.'),
  currentRetry: 0,
  get currentTest() {
    const { test } = state;
    return test ? { title: test.title, titlePath: test.titlePath() } : null;
  },
  ...listening('file', () => Cypress),
};
Object.defineProperty(Cypress.Commands, 'getAll', { value: () => [...commands.keys()] });

/** `Cypress.Blob`: between strings, buffers, pictures and blobs. */
function blobs() {
  const fromBytes = (bytes, type) => new Blob([bytes], { type });
  const bytes = (binary) => Uint8Array.from(binary, (sign) => sign.charCodeAt(0));
  const binaryOf = async (blob) => Array.from(new Uint8Array(await blob.arrayBuffer()), (code) => String.fromCharCode(code)).join('');
  return {
    createBlob: (parts, options) => new Blob(parts, typeof options === 'string' ? { type: options } : options),
    base64StringToBlob: (text, type = '') => fromBytes(bytes(atob(text)), type),
    binaryStringToBlob: (text, type = '') => fromBytes(bytes(text), type),
    arrayBufferToBlob: fromBytes,
    dataURLToBlob: (url) => fromBytes(bytes(atob(url.replace(/^[^,]+,/, ''))), /data:([^;]+)/.exec(url)?.[1] ?? ''),
    blobToBase64String: async (blob) => btoa(await binaryOf(blob)),
    blobToBinaryString: binaryOf,
    blobToDataURL: async (blob) => `data:${blob.type};base64,${btoa(await binaryOf(blob))}`,
    blobToArrayBuffer: (blob) => blob.arrayBuffer(),
    arrayBufferToBinaryString: (buffer) => binaryOf(new Blob([buffer])),
    binaryStringToArrayBuffer: (text) => bytes(text).buffer,
    createObjectURL: (blob) => URL.createObjectURL(blob),
    revokeObjectURL: (url) => URL.revokeObjectURL(url),
    async imgSrcToDataURL(src, type = 'image/png') {
      const image = Object.assign(new Image(), { crossOrigin: 'anonymous', src });
      await image.decode();
      const canvas = Object.assign(document.createElement('canvas'), { width: image.width, height: image.height });
      canvas.getContext('2d').drawImage(image, 0, 0);
      return canvas.toDataURL(type);
    },
    async imgSrcToBlob(src, type) {
      return this.dataURLToBlob(await this.imgSrcToDataURL(src, type));
    },
  };
}

Object.assign(cy, {
  ...listening('test', () => cy),
  state: stateOf,
  config: (...given) => Cypress.config(...given),
  stub: boxes.stub,
  spy: boxes.spy,
  /** Runs a command at once, without the queue. */
  now(name, ...given) {
    const definition = commands.get(name) ?? stop(`Could not find a command for: \`${name}\`.`);
    const command = new Command(name, given, new Chainer().chainerId, definition.subject === false);
    if (definition.isQuery) return definition.run.apply(command, given);
    const outer = state.running.at(-1);
    state.running.push(command);
    if (definition.subject !== false) {
      const [subject] = given;
      Object.assign(command, { subject, args: given.slice(1), ask: () => subject });
    }
    let result;
    try {
      result = definition.run.apply(definition.isOwn ? command : state.context, given);
    } finally {
      state.running.splice(state.running.indexOf(command), 1);
    }
    void outer;
    return Bluebird.resolve(result).then((value) => (command.keeps === undefined ? (value === undefined || command.keepsChain ? command.subject : handedOn(value)) : handedOn(command.keeps)));
  },
  getSubjectFromChain: (chain) => (chain ? subjectOf(chain) : undefined),
  timeout: (ms) => state.runnable?.timeout(ms),
  retry: async (fn) => {
    await wait(50);
    return fn();
  },
  isCy: Cypress.isCy,
  $$: (selector, context) => $(selector, context ?? page.document),
  getRemotejQueryInstance: (subject) => (isJQuery(subject) && page.window.jQuery ? page.window.jQuery(subject.toArray()) : undefined),
  verifyUpcomingAssertions: NOT_HERE('cy.verifyUpcomingAssertions()'),
  queue: {
    get: () => state.queue,
    names: () => state.queue.map(({ name }) => name),
    get length() {
      return state.queue.length;
    },
  },
});

// Known by name, and not yet done: they say so instead of passing.
for (const name of major < 16 ? ['mount'] : ['mount', 'getByRole', 'getByLabelText', 'getByText', 'getByPlaceholderText', 'getByTestId', 'getByAltText', 'getByTitle', 'getByDisplayValue']) {
  define(name, { subject: 'optional', isMissing: true, run: () => missing(`\`cy.${name}()\``) });
}
if (major >= 15) define('prompt', { subject: 'optional', isMissing: true, run: () => stop('EveryTest cannot do `cy.prompt()` yet. In Cypress an AI model turns its steps into commands, which takes a Cypress Cloud account. Put the commands that it generated into the test instead.', { isMissing: true }) });
if (major >= 15) parent('env', async function (names) {
  if (!Array.isArray(names) || names.some((name) => typeof name !== 'string')) stop('`cy.env()` must be passed an array of strings.');
  this.keeps = await call('env', { names });
});
if (major >= 15) Cypress.expose = mapped(() => config.values.expose ?? (config.values.expose = {}));

Object.assign(window, { Cypress, cy, chai, expect: chai.expect, assert: chai.assert });
