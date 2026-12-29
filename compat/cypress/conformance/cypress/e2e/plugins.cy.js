// What many projects add to Cypress.
import '@testing-library/cypress/add-commands';
import 'cypress-axe';
import 'cypress-file-upload';
import 'cypress-plugin-tab';
import 'cypress-real-events';
import 'cypress-wait-until';

describe('plugins', () => {
  it('testing library', () => {
    show('<label for="n">Name</label><input id="n" placeholder="Your name"><button>Send it</button><p data-testid="t">text</p>');
    cy.findByLabelText('Name').type('x').should('have.value', 'x');
    cy.findByRole('button', { name: /send/i }).click().should('have.focus');
    cy.findByTestId('t').should('have.text', 'text');
    cy.findAllByText(/text/).should('have.length', 1);
    cy.findByPlaceholderText('Your name').should('exist');
    cy.findByText('nowhere').should('not.exist');
  });
  it('testing library, failing', () => {
    failsWith('Unable to find');
    show('<p>x</p>');
    cy.findByText('nowhere', { timeout: 200 });
  });
  it('real events', () => {
    show('<style>#b:hover { color: rgb(1, 2, 3) }</style><button id="b">x</button><input id="i"><script>b.onclick = (e) => { document.title = String(e.isTrusted) }</script>');
    cy.get('#b').realClick();
    cy.title().should('eq', 'true');
    cy.get('#b').realHover().should('have.css', 'color', 'rgb(1, 2, 3)');
    cy.get('#i').realClick().realType('typed');
    cy.get('#i').should('have.value', 'typed');
    cy.realPress('Tab');
  });
  it('tab', () => {
    show('<input id="a"><input id="b">');
    cy.get('#a').focus().tab();
    cy.focused().should('have.id', 'b');
  });
  it('wait until', () => {
    let turns = 0;
    cy.waitUntil(() => ++turns > 2, { interval: 20 });
    cy.then(() => note('turns', turns));
  });
  it('file upload', () => {
    show('<input type="file"><script>document.querySelector("input").onchange = (e) => { document.title = e.target.files[0].name }</script>');
    cy.get('input').attachFile('user.json');
    cy.title().should('eq', 'user.json');
  });
  it('axe', () => {
    show('<main><h1>x</h1><img src="/x.png"></main>');
    cy.injectAxe();
    cy.checkA11y('main', { runOnly: ['image-alt'] }, (found) => note('found', found.map(({ id }) => id)), true);
  });
});
