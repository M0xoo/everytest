// A file that cannot be loaded fails as a whole, and the others run all the same.
it('never runs', () => {});
throw new Error('outside of a test');
