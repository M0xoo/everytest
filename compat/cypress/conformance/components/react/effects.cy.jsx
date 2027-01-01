import { watch } from '../support/told';
import { Counter } from './Counter';

describe('mount', () => {
  it('once', () => {
    watch('react-mount-once');
    cy.mount(<Counter start={1} />);
    cy.wait(100);
  });
  it('twice', () => {
    watch('react-mount-twice');
    cy.mount(<Counter start={1} />);
    cy.wait(100);
    cy.mount(<Counter start={2} />);
    cy.wait(100);
  });
});
