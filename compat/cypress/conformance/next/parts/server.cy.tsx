import { Counter } from './Counter';
import { metadata } from './server';

it('may not use what is for the server', () => {
  note('metadata', metadata);
  cy.mount(<Counter start={1} />);
});
