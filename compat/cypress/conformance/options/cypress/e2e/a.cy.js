const NAMES = ['config', 'file', 'both', 'word', 'number', 'yes', 'no', 'empty', 'address', 'list', 'object', 'spaced'];

describe('options of the command line', () => {
  it('are settings', () => {
    note('settings', ['viewportWidth', 'viewportHeight', 'defaultCommandTimeout', 'retries', 'requestTimeout', 'baseUrl'].map((name) => [name, Cypress.config(name)]));
    cy.task('told').then((told) => { note('told', told); });
  });

  it('are variables', () => {
    if (cy.env) cy.env(NAMES).then((values) => { note('env', values); });
    else note('env', NAMES.map((name) => [name, Cypress.env(name)]));
  });

  it('are open values', () => {
    if (Cypress.expose) note('exposed', ['stage', 'level'].map((name) => [name, Cypress.expose(name)]));
  });
});
