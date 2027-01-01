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

/** Opens a page for a test file and runs it there, behind its support file. All tests of the file share this page. */
window.__everytest_open = async (spec) => {
  page.renew();
  const { frame } = page;
  const isOpen = new Promise((resolve) => frame.addEventListener('load', resolve, { once: true }));
  const named = component.isTheirs && new Promise((resolve) => (Cypress.onSpecWindow = (_win, loads) => resolve(loads)));
  frame.src = `${component.page}?specPath=${encodeURI(spec.absolute)}`;
  await isOpen;
  const loads = named
    ? await Promise.race([named, new Promise((resolve) => setTimeout(resolve, 10_000, [() => { throw new Error('the page of the `devServer` in the config did not call `Cypress.onSpecWindow`, so no test was loaded'); }]))])
    : [component.support, `${component.files}${encodeURI(spec.absolute)}`].filter(Boolean).map((address) => () => frame.contentWindow.__everytest_import(address));
  for (const load of loads) {
    try {
      await load();
    } catch (error) {
      loadErrors.push(toError(error));
      return;
    }
  }
};

if (component) {
  // The page of a server of the project's own says so before it loads the test file. It is known here already.
  Cypress.action = (name) => {
    if (name !== 'app:window:before:load') throw new Error(`\`Cypress.action('${name}')\` is not supported yet`);
  };
  for (const name of ['visit', 'origin', 'session']) {
    commands.get(name).run = () => {
      throw new Error(`cy.${name} from a component spec is not allowed`);
    };
  }
  commands.get('reload').run = () => stop('`cy.reload()` would load this test file again and begin anew, without an end. Cypress does the same in component tests.');
}
