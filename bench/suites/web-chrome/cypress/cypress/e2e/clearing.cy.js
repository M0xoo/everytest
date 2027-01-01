beforeEach(() => {
  cy.visit('/');
  cy.add('Buy milk', 'Walk the dog', 'Read a book');
});

it('deletes a todo', () => {
  // Cypress has no hover, and its docs say to force what only shows then.
  cy.contains('li', 'Walk the dog').find('.destroy').click({ force: true });
  cy.titles('Buy milk', 'Read a book');
  cy.get('.todo-count').should('have.text', '2 items left');
});

it('clears the completed todos', () => {
  cy.contains('li', 'Buy milk').find('.toggle').check();
  cy.contains('button', 'Clear completed').click();
  cy.titles('Walk the dog', 'Read a book');
});

it('shows only the active todos', () => {
  cy.contains('li', 'Buy milk').find('.toggle').check();
  cy.contains('a', 'Active').click();
  cy.titles('Walk the dog', 'Read a book');
  cy.location('hash').should('equal', '#/active');
});
