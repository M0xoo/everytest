import './global.css';
import { mount } from 'cypress/react';

declare global {
  const note: (name: string, value?: unknown) => void;
  const __BUILT__: unknown;
  const __GIVEN__: unknown;
  namespace Cypress {
    interface Chainable { mount: typeof mount }
  }
}
Cypress.Commands.add('mount', mount);

let facts: unknown[] = [];
Object.assign(globalThis, { note: (name: string, value?: unknown) => facts.push([name, value === undefined ? '(undefined)' : JSON.parse(JSON.stringify(value))]) });
beforeEach(() => { facts = []; });
afterEach(function () {
  cy.task('facts', { title: this.currentTest!.fullTitle(), attempt: Cypress.currentRetry, facts }, { log: false });
});
