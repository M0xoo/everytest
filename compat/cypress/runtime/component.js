// Tests of components: the test file runs in the frame, in the same page as what it shows.

const component = window.__everytest_given.component ?? null;

const SHARED = [
  'describe', 'context', 'suite', 'xdescribe', 'xcontext', 'it', 'specify', 'test', 'xit', 'xspecify', 'before', 'beforeEach', 'afterEach', 'after',
  'suiteSetup', 'suiteTeardown', 'setup', 'teardown', 'Mocha', 'mocha', 'cy', 'chai', 'expect', 'assert',
];
/** Gives the page what a test file finds in its window. */
const share = (win) => {
  for (const name of SHARED) win[name] = window[name];
  if (component.hasNode) Object.assign(win, { global: win, process: processLike });
};

const isGone = (name) => () => `\`${name}\` is no longer supported.`;
const REMOVED = {
  'mount.alias': (name) => `passing \`alias\` to mounting options is no longer supported. Use mount(...).as('${name}') instead.`,
  'mount.cleanup_styles': isGone('cleanupStyles'),
  'mount.inject_styles_before_element': isGone('injectStylesBeforeElement'),
  'mount.mount_callback': isGone('mountCallback'),
  'mount.mount_hook': isGone('mountHook'),
  'mount.removed_style_mounting_options': (name) => `The \`${name}\` mounting option is no longer supported.`,
  'mount.unmount': isGone('unmount'),
  'mount.vue_yielded_value': () => 'As of Cypress 11, mount now yields an object with VueWrapper and the component as properties. Destructure using `{ wrapper, component }` to access the VueWrapper and component.',
};

/** What the support file left, for a test file that is read again behind it. */
let supported = null;
const keepSupport = () => {
  const { hooks, settings } = root;
  supported = { commands: new Map(commands), listeners: new Map(listeners.file), hooks: lodash.mapValues(hooks, (all) => [...all]), settings: { ...settings } };
};
/** Forgets the test file alone: what its support file did to the page is still there. */
const backToSupport = () => {
  const { commands: own, listeners: heard, hooks, settings } = supported;
  for (const name of [...commands.keys()]) {
    if (own.has(name)) continue;
    delete cy[name];
    delete Chainer.prototype[name];
  }
  commands.clear();
  for (const [name, definition] of own) commands.set(name, definition);
  for (const [name, all] of heard) listeners.file.set(name, all);
  Object.assign(root, { hooks: lodash.mapValues(hooks, (all) => [...all]), settings: { ...settings } });
};

/** Opens a page for a test file and runs it there, behind its support file. All tests of the file share this page. */
window.__everytest_open = async (spec) => {
  page.renew();
  const { frame } = page;
  const isOpen = new Promise((resolve) => frame.addEventListener('load', resolve, { once: true }));
  const named = component.isTheirs && new Promise((resolve) => (Cypress.onSpecWindow = (_win, loads) => resolve(loads)));
  frame.src = `${component.page}?specPath=${encodeURI(spec.absolute)}`;
  await isOpen;
  if (journal.after !== null) chance.install(frame.contentWindow);
  if (!component.support) keepSupport();
  const loads = named
    ? await Promise.race([named, new Promise((resolve) => setTimeout(resolve, 10_000, [() => { throw new Error('the page of the `devServer` in the config did not call `Cypress.onSpecWindow`, so no test was loaded'); }]))])
    : [component.support, `${component.files}${encodeURI(spec.absolute)}`].filter(Boolean).map((address) => () => frame.contentWindow.__everytest_import(address));
  for (const [index, load] of loads.entries()) {
    try {
      await load();
      if (component.support && !index) keepSupport();
    } catch (error) {
      loadErrors.push(toError(error));
      return;
    }
  }
};

if (component) {
  // For our own `mount`, in the page.
  Object.defineProperty(Cypress, 'everytest', { value: { get isCarrying() { return journal.isCarrying; }, mounts: (work, ...given) => Object.assign(work, { mounts: given }) } });
  // The page of a server of the project's own says so before it loads the test file. It is known here already.
  Cypress.action = (name) => {
    if (name !== 'app:window:before:load') throw new Error(`\`Cypress.action('${name}')\` is not supported yet`);
  };
  // The `mount` that is installed with Cypress 13 asks for these.
  if (major < 14) Cypress.utils = { throwErrByPath: (path, value) => stop(`${REMOVED[path]?.(value) ?? missing(`\`Cypress.utils.throwErrByPath('${path}')\``)}\n\nhttps://on.cypress.io/migration-11-0-0-component-testing-updates`) };
  for (const name of ['visit', 'origin', 'session']) {
    commands.get(name).run = () => {
      throw new Error(`cy.${name} from a component spec is not allowed`);
    };
  }
  commands.get('reload').run = () => stop('`cy.reload()` would load this test file again and begin anew, without an end. Cypress does the same in component tests.');
}
