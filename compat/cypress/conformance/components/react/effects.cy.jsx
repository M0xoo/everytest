import { watch } from '../support/told';
import { Counter } from './Counter';

describe('mount', () => {
  it('once', () => {
    watch(`${__PROJECT__}-mount-once`);
    cy.mount(<Counter start={1} />);
    cy.wait(100);
  });
  it('twice', () => {
    watch(`${__PROJECT__}-mount-twice`);
    cy.mount(<Counter start={1} />);
    cy.wait(100);
    cy.mount(<Counter start={2} />);
    cy.wait(100);
  });
});
