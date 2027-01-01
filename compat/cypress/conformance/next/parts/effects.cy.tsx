import { watch } from '../../components/support/told';
import { Counter } from './Counter';

describe('mount', () => {
  it('once', () => {
    watch('next-mount-once');
    cy.mount(<Counter start={1} />);
    cy.wait(100);
  });
  it('twice', () => {
    watch('next-mount-twice');
    cy.mount(<Counter start={1} />);
    cy.wait(100);
    cy.mount(<Counter start={2} />);
    cy.wait(100);
  });
});
