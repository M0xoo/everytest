import { useEffect } from 'react';
import { watch } from '../support/told';
import { Counter } from './Counter';

/** Tells the server much as it goes, which is when the file is over. */
const Leaving = () => {
  useEffect(
    () => () => {
      for (let count = 0; count < 100; count++) navigator.sendBeacon(`http://localhost:4600/seen?for=${__PROJECT__}-mount-leaves`, JSON.stringify({ page: 1, count, what: ['left', count] }));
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
    cy.mount(<Leaving />);
  });
});
