import { h, Transition } from 'vue';
import * as theMount from 'the-mount';
import Aliased from '@parts/Counter.vue';
import { Broken, BrokenLater } from './broken';
import Counter from './Counter.vue';

const root = () => document.querySelector('[data-cy-root]').innerHTML.replace(/data-v-\w+/g, 'data-v-…');
const orderSince = (from) => window.order.slice(from);

describe('mount', () => {
  it('has these parts', () => note('exports', Object.keys(theMount).sort()));

  it('shows a component', () => {
    cy.mount(Counter).then((given) => {
      note('given', Object.keys(given).sort());
      note('wrapper', [typeof given.wrapper?.setProps, typeof given.wrapper?.find, typeof given.component, Cypress.vueWrapper === given.wrapper, typeof Cypress.vue]);
    });
    cy.then(() => note('root', root()));
    cy.get('output').should('have.css', 'color', 'rgb(1, 2, 3)').and('have.text', '0');
    cy.contains('button', 'add').click().click();
    cy.get('output').should('have.text', '2');
    cy.get('button').then(($one) => note('size', [$one.outerWidth(), $one.outerHeight()]));
  });
  it('is gone in the next test', () => {
    note('root', root());
    note('order', orderSince(0));
  });

  it('takes properties, slots and listeners', () => {
    cy.mount(Counter, { props: { start: 3, onCount: cy.stub().as('onCount') }, slots: { default: () => h('b', 'inside') } });
    cy.get('button').click();
    cy.get('@onCount').should('have.been.calledOnceWith', 4);
    cy.get('b').should('have.text', 'inside');
    cy.get('input').type('ab');
    cy.then(() => note('order', orderSince(-3)));
  });

  it('tells what was sent, and takes other properties', () => {
    cy.mount(Counter).as('mounted');
    cy.get('button').click();
    cy.get('@mounted').then(({ wrapper }) => {
      note('sent', wrapper.emitted('count'));
      return wrapper.setProps({ name: 'other' });
    });
    cy.get('input').should('have.value', 'other');
  });

  it('takes what is global', () => {
    const Uses = { render() { return h('p', [this.$said, h(this.$.appContext.components.Inner)]); } };
    cy.mount(Uses, { global: { mocks: { $said: 'said ' }, components: { Inner: { render: () => h('i', 'inner') } }, plugins: [{ install: () => window.order.push('plugin') }] } });
    cy.get('[data-cy-root] p').should('have.text', 'said inner').then(() => note('order', orderSince(-1)));
  });

  it('takes a node', () => {
    cy.mount(() => h(Counter, { start: 7 })).get('output').should('have.text', '7');
  });

  it('shows another in its place', () => {
    const from = window.order.length;
    cy.mount(Counter, { props: { name: 'one' } });
    cy.mount(Counter, { props: { name: 'two', start: 5 } });
    cy.get('output').should('have.length', 1).and('have.text', '5');
    cy.then(() => note('order', orderSince(from)));
  });

  it('logs', () => {
    const logs = [];
    cy.on('log:added', ({ name, message, state, displayName }) => logs.push([name, displayName ?? null, message, state]));
    cy.mount(Counter);
    cy.mount(Counter, { log: false });
    cy.mount({ name: 'Named', render: () => h('p') });
    cy.mount({ render: () => h('p') });
    cy.mount(() => h('p'));
    cy.then(() => note('logs', logs.filter(([name]) => name !== 'then')));
  });

  it('shows transitions, and writes itself down', () => {
    cy.mount({ render: () => h(Transition, null, { default: () => h('p', [h('b', 'one'), h('i', 'two')]) }) }).then(({ wrapper }) => note('html', wrapper.html()));
    cy.then(() => note('root', root()));
  });

  for (const option of ['alias', 'style', 'styles', 'stylesheet', 'stylesheets', 'cssFile', 'cssFiles', 'css']) {
    it(`is given ${option}`, () => {
      failsWith();
      cy.mount(Counter, { [option]: 'x' });
      cy.then(() => note('root', root()));
    });
  }
  (theMount.mountCallback ? it : it.skip)('exports mountCallback', () => {
    failsWith();
    theMount.mountCallback(Counter)();
  });
  for (const name of ['find', 'setProps', 'vm', 'unmount']) {
    it(`gives ${name}`, () => {
      failsWith();
      cy.mount(Counter).then((given) => note(name, typeof given[name]));
    });
  }

  it('is an alias for the bundler', () => { cy.mount(Aliased).get('output').should('exist'); });

  it('has its root in the page', () => {
    failsWith();
    document.querySelector('[data-cy-root]').removeAttribute('data-cy-root');
    cy.mount(Counter);
  });
  it('has none in the next test', () => {
    note('roots', document.querySelectorAll('[data-cy-root]').length);
    document.querySelector('#around + div').setAttribute('data-cy-root', '');
  });
});

describe('must fail', () => {
  it('a component that breaks', () => { cy.mount(Broken); });
  it('a component that breaks later', () => {
    cy.mount(BrokenLater);
    cy.wait(200);
  });
  it('a wrong count', () => {
    cy.mount(Counter);
    cy.get('button').click();
    cy.get('output').should('have.text', '2');
  });
  it('the test behind them runs', () => {
    note('root', root());
    cy.mount(Counter).get('output').should('have.text', '0');
  });
});
