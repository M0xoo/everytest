import './commands';

// What a test saw goes to a file, so that two runs can be compared in more than whether it passed.
let facts = [];
const plain = (value) => {
  if (value === undefined) return '(undefined)';
  if (typeof value === 'function') return '(function)';
  if (value instanceof Error || (value && value.name && value.message)) return `${value.name}: ${value.message}`;
  if (value && value.jquery) return value.toArray().map(plain);
  if (value && value.nodeType === 1) return `<${value.localName}${value.id ? ` id=${value.id}` : ''}>`;
  if (value && value.nodeType === 9) return '(document)';
  if (value && value.window === value) return '(window)';
  if (Array.isArray(value)) return value.map(plain);
  if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([key, one]) => [key, plain(one)]));
  return value;
};
globalThis.note = (name, value) => facts.push([name, plain(value)]);

/** Opens a page with this body. */
globalThis.show = (body, options) => cy.visit(`/html?body=${encodeURIComponent(body)}`, { log: false, ...options });

/** Expects the test to fail with this, and notes how it was said. */
globalThis.failsWith = (...parts) => {
  cy.on('fail', (error) => {
    note('failure', `${error.name}: ${error.message}`);
    for (const part of parts) expect(error.message).to.include(part);
  });
};

/** Says something to the browser itself. */
globalThis.toBrowser = (command, params = {}) => Cypress.automation('remote:debugger:protocol', { command, params });

beforeEach(() => {
  facts = [];
  // Now and then the window of Cypress loses the focus, and Cypress sends other events then: `focus.cy.js` compares both on purpose.
  return toBrowser('Emulation.setFocusEmulationEnabled', { enabled: true });
});
afterEach(function () {
  // The config's short `taskTimeout` is there to be seen by a test. This only writes down, with the limit Cypress has by itself.
  cy.task('facts', { title: this.currentTest.fullTitle(), attempt: Cypress.currentRetry, facts }, { log: false, timeout: 60_000 });
});
