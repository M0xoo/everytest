import { watch } from '../support/told';
import Counter from './Counter.vue';

describe('mount', () => {
  it('once', () => {
    watch('vue-mount-once');
    cy.mount(Counter, { props: { start: 1 } });
    cy.wait(100);
  });
  it('twice', () => {
    watch('vue-mount-twice');
    cy.mount(Counter, { props: { start: 1 } });
    cy.wait(100);
    cy.mount(Counter, { props: { start: 2 } });
    cy.wait(100);
  });
});
