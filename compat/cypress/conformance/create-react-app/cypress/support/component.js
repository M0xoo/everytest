import { mount } from 'cypress/react18';

Cypress.Commands.add('mount', mount);

let facts = [];
window.note = (name, value) => facts.push([name, value === undefined ? '(undefined)' : JSON.parse(JSON.stringify(value))]);
beforeEach(() => { facts = []; });
afterEach(function () {
  cy.task('facts', { title: this.currentTest.fullTitle(), attempt: Cypress.currentRetry, facts }, { log: false });
});
