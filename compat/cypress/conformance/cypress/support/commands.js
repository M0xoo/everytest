Cypress.Commands.add('byId', (id) => cy.get(`#${id}`));
Cypress.Commands.add('shout', { prevSubject: true }, (subject, mark = '!') => `${subject}${mark}`);
Cypress.Commands.add('pressTwice', { prevSubject: 'element' }, (subject) => {
  cy.wrap(subject).click();
  cy.wrap(subject).click();
});
Cypress.Commands.add('either', { prevSubject: 'optional' }, (subject) => cy.wrap(subject ? 'with' : 'without'));
Cypress.Commands.add('plainValue', () => 42);
Cypress.Commands.add('later', () => new Promise((resolve) => setTimeout(resolve, 20, 'later')));
Cypress.Commands.addAll({ one: () => cy.wrap(1), two: () => cy.wrap(2) });
Cypress.Commands.overwrite('screenshot', (original, ...rest) => original(...rest));
Cypress.Commands.overwriteQuery('title', function (original, ...rest) {
  return original.apply(this, rest);
});
