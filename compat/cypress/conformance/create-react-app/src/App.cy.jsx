import { App } from './App';

const colour = (selector) => cy.get(selector).then(([one]) => note(selector, getComputedStyle(one).color));

it('shows styles, pictures and the environment', () => {
  cy.mount(<App />);
  colour('output');
  colour('button');
  cy.get('p').then(([one]) => note('name', one.textContent));
  cy.get('svg circle').should('exist');
  cy.get('img').should(([one]) => expect(one.naturalWidth).to.equal(10)).then(([one]) => note('picture', one.src.replace(location.origin, '').slice(0, 60)));
  cy.get('button').click().get('output').should('have.text', '1');
});

it('knows what it is built for', () => {
  note('environment', [process.env.NODE_ENV, process.env.PUBLIC_URL, typeof window.process]);
});

it('asks for a public file, and for one that is not there', () => {
  for (const path of ['/public.txt', '/not/there.json', '/']) {
    cy.wrap(null).then(() => fetch(path, { headers: { accept: 'application/json' } }).then(async (answer) => note(path, [answer.status, (await answer.text()).slice(0, 30)])));
  }
});

it('must fail', () => {
  cy.mount(<App />).get('output').should('have.text', '1');
});
