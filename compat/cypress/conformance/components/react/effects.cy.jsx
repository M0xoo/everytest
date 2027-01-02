import { useEffect } from 'react';
import { watch } from '../support/told';
import { Counter } from './Counter';

// When the file is over, Cypress before 16 loses a part of this many itself.
const REPORTS = Number.parseInt(Cypress.version, 10) < 16 ? 1 : 100;
/** Tells the server much as it goes, which is when the file is over. */
const Leaving = () => {
  useEffect(
    () => () => {
      for (let count = 0; count < REPORTS; count++) navigator.sendBeacon(`http://localhost:4600/seen?for=${__PROJECT__}-mount-last`, JSON.stringify({ page: 1, count, what: ['left', count] }));
    },
    [],
  );
  return <p>here</p>;
};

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
  it('last', () => {
    cy.mount(<p>first</p>);
    cy.mount(<Leaving />);
  });
});
