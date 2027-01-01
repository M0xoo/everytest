Cypress.Commands.add('add', (...titles) => {
  titles.forEach((title) => cy.get('.new-todo').type(`${title}{enter}`));
});
Cypress.Commands.add('titles', (...titles) => {
  cy.get('.todo-list li').should(($items) => {
    expect([...$items].map((item) => item.textContent)).to.deep.equal(titles);
  });
});
