beforeEach(() => cy.visit('/'));

it('adds a todo', () => {
  cy.add('Buy milk');
  cy.titles('Buy milk');
  cy.get('.new-todo').should('have.value', '');
  cy.get('.todo-count').should('have.text', '1 item left');
});

it('adds three todos', () => {
  cy.add('Buy milk', 'Walk the dog', 'Read a book');
  cy.titles('Buy milk', 'Walk the dog', 'Read a book');
  cy.get('.todo-count').should('have.text', '3 items left');
});

it('trims spaces', () => {
  cy.add('   Buy milk   ');
  cy.titles('Buy milk');
});
