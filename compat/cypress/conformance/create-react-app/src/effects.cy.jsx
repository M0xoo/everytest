import { App } from './App';
import { watch } from './told';

describe('mount', () => {
  it('once', () => {
    watch('create-react-app-mount-once');
    cy.mount(<App start={1} />);
    cy.wait(100);
  });
  it('twice', () => {
    watch('create-react-app-mount-twice');
    cy.mount(<App start={1} />);
    cy.wait(100);
    cy.mount(<App start={2} />);
    cy.wait(100);
  });
});
