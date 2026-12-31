beforeEach(() => {
  cy.visit('/');
  cy.add('Buy milk');
  cy.get('.todo-list li label').dblclick();
});

it('edits a todo', () => {
  cy.get('.edit').should('have.value', 'Buy milk').clear().type('Buy oat milk{enter}');
  cy.titles('Buy oat milk');
});

it('cancels an edit', () => {
  cy.get('.edit').clear().type('Buy oat milk{esc}');
  cy.get('.edit').should('not.be.visible');
  cy.titles('Buy milk');
});

it('removes a todo edited to nothing', () => {
  cy.get('.edit').clear().type('{enter}');
  cy.get('.todo-list li').should('not.exist');
});
