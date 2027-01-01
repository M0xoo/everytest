// What the reporters of the run before have written.
it('is there', () => {
  cy.task('written').then((files) => {
    for (const [name, text] of files) note(name, text);
  });
});
