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
  frame.src = `${component.page}?specPath=${encodeURI(spec.absolute)}`;
  await isOpen;
  for (const address of [component.support, `${component.files}${encodeURI(spec.absolute)}`].filter(Boolean)) {
    try {
      await frame.contentWindow.__everytest_import(address);
    } catch (error) {
      loadErrors.push(toError(error));
      return;
    }
  }
};

if (component) {
  for (const name of ['visit', 'origin', 'session']) {
    commands.get(name).run = () => {
      throw new Error(`cy.${name} from a component spec is not allowed`);
    };
  }
  commands.get('reload').run = () => stop('`cy.reload()` would load this test file again and begin anew, without an end. Cypress does the same in component tests.');
}
