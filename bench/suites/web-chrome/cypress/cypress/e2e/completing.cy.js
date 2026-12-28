beforeEach(() => {
  cy.visit('/');
  cy.add('Buy milk', 'Walk the dog', 'Read a book');
});

it('completes a todo', () => {
  cy.contains('li', 'Walk the dog').find('.toggle').check();
  cy.contains('li', 'Walk the dog').should('have.class', 'completed');
  cy.get('.todo-count').should('have.text', '2 items left');
});

it('completes all todos', () => {
  cy.contains('label', 'Mark all as complete').click();
  cy.get('.todo-list li.completed').should('have.length', 3);
  cy.get('.todo-count').should('have.text', '0 items left');
});

it('opens a completed todo again', () => {
  cy.contains('li', 'Walk the dog').find('.toggle').check();
  cy.get('.todo-count').should('have.text', '2 items left');
  cy.contains('li', 'Walk the dog').find('.toggle').uncheck();
  cy.get('.todo-count').should('have.text', '3 items left');
});
