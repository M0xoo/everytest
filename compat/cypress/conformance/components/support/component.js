import './commands';

// What happened in the page, in order. It tells whether tests share a page.
window.order ??= [];
window.order.push('support');

// Who waits for an answer, and in which order they are told. Installed `mount` functions rely on it.
const events = [];
for (const name of ['test:before:run', 'test:before:run:async', 'test:before:after:run:async', 'test:after:run']) {
  Cypress.on(name, (attributes, test) => {
    events.push([name, attributes?.title, attributes?.state ?? null, test?.title ?? null]);
    if (name.endsWith(':async')) return new Promise((done) => setTimeout(done, 20)).then(() => void events.push([`${name} is over`]));
  });
}
window.events = events;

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
