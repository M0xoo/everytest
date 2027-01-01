import './commands';

// What happened in the page, in order. It tells whether tests share a page.
window.order ??= [];
window.order.push('support');

let facts = [];
globalThis.note = (name, value) => facts.push([name, value === undefined ? '(undefined)' : JSON.parse(JSON.stringify(value))]);
globalThis.failsWith = (...parts) => {
  cy.on('fail', (error) => {
    note('failure', `${error.name}: ${error.message}`);
    for (const part of parts) expect(error.message).to.include(part);
  });
};

before(() => { window.order.push('before'); });
beforeEach(() => {
  facts = [];
  window.order.push('beforeEach');
});
afterEach(function () {
  window.order.push('afterEach');
  cy.task('facts', { title: this.currentTest.fullTitle(), attempt: Cypress.currentRetry, facts }, { log: false });
});
