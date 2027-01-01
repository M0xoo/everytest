describe('a promise that waits for commands', () => {
  const works = {
    'by giving them': async () => cy.wrap('inside', { log: false }),
    'for the last': () => new Promise((done) => cy.wrap('inside', { log: false }).then(done)),
    'and gives something else': () => new Cypress.Promise((done) => cy.wrap('inside', { log: false }).then(() => done('given'))),
    'of several': () => new Cypress.Promise((done) => {
      cy.wrap('first', { log: false });
      cy.wrap('second', { log: false }).then(() => cy.wrap('third', { log: false }).then(done));
    }),
    'one after another': async () => {
      const first = await cy.wrap('first', { log: false });
      note('first', first);
      const second = await cy.wrap('second', { log: false });
      note('second', second);
      return `${first} ${second}`;
    },
  };
  for (const [what, work] of Object.entries(works))
    it(what, () => {
      cy.wrap('subject').then(work).then((value) => note('behind', value));
    });
});
