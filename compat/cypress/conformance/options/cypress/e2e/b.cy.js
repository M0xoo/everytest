it('runs b', () => { note('ran', Cypress.spec.name); });

it('knows where it runs', () => {
  note('spec', Cypress.spec);
  note('browser', ['name', 'family', 'isHeaded', 'isHeadless'].map((name) => [name, Cypress.browser[name]]));
  note('folders', ['projectName', 'projectRoot', 'configFile', 'fixturesFolder', 'screenshotsFolder'].map((name) => [name, Cypress.config(name)]));
});
