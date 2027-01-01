import { mount } from 'the-mount';
import { StrictMode, useState, version } from 'react';
import ReactDom from 'react-dom';
import { Counter as Aliased } from '@parts/Counter';
import * as theMount from 'the-mount';
import * as utils from 'cypress/mount-utils';
import { Broken, BrokenLater, Counter } from './Counter';

const root = () => document.querySelector('[data-cy-root]').innerHTML;
const orderSince = (from) => window.order.slice(from);
const isOld = Number.parseInt(version, 10) < 18;

describe('mount', () => {
  it('has these parts', () => note('exports', Object.keys(theMount).sort()));

  it('shows a component', () => {
    cy.mount(<Counter />).then((given) => note('given', Object.keys(given).sort()));
    cy.then(() => note('root', root()));
    cy.get('output').should('have.css', 'color', 'rgb(1, 2, 3)').and('have.text', '0');
    cy.contains('button', 'add').click().click();
    cy.get('output').should('have.text', '2');
    cy.get('button').then(($one) => note('size', [$one.outerWidth(), $one.outerHeight(), $one[0].className !== 'add']));
  });
  it('is gone in the next test', () => {
    note('root', root());
    note('order', orderSince(0));
    note('styles', document.querySelectorAll('head style').length > 1);
  });

  it('hears of events', () => {
    cy.mount(<Counter onCount={cy.stub().as('onCount')} />);
    cy.get('button').click();
    cy.get('@onCount').should('have.been.calledOnceWith', 1);
    cy.get('input').type('ab{backspace}c').should('have.value', 'counterac');
    cy.then(() => note('order', orderSince(-4)));
  });

  it('shows another in its place', () => {
    const from = window.order.length;
    cy.mount(<Counter name="one" />);
    cy.mount(<Counter name="two" start={5} />);
    cy.get('output').should('have.length', 1).and('have.text', '5');
    cy.then(() => note('order', orderSince(from)));
  });

  it('gives a component other properties', () => {
    const from = window.order.length;
    cy.mount(<Counter name="one" />).then(({ rerender }) => {
      cy.get('button').click();
      rerender(<Counter name="two" />).then((given) => note('given', Object.keys(given ?? {}).sort()));
    });
    cy.get('output').should('have.text', '1');
    cy.then(() => note('order', orderSince(from)));
  });

  it('runs twice what is strict', () => {
    const from = window.order.length;
    cy.mount(<Counter name="strict" />, { strict: true });
    cy.mount(<StrictMode><Counter name="inside" /></StrictMode>);
    cy.then(() => note('order', orderSince(from)));
  });

  it('is there at once', () => {
    mount(<Counter />);
    note('before the queue runs', root());
    cy.then(() => note('behind it', root() !== ''));
  });

  it('logs', () => {
    const logs = [];
    cy.on('log:added', ({ name, message, state, displayName }) => logs.push([name, displayName ?? null, message, state]));
    cy.mount(<Counter />);
    cy.mount(<Counter />, { log: false });
    cy.mount(<><Counter /><p>two</p></>);
    cy.then(() => note('logs', logs.filter(([name]) => name !== 'then')));
  });

  it('is an alias for the bundler', () => {
    cy.mount(<Aliased />).get('output').should('exist');
  });

  for (const name of ['mountHook', 'unmount']) {
    (theMount[name] ? it : it.skip)(`exports ${name}`, () => {
      failsWith();
      theMount[name](() => useState('first'));
    });
  }
  for (const option of ['alias', 'style', 'styles', 'stylesheet', 'stylesheets', 'cssFile', 'cssFiles', 'css']) {
    it(`is given ${option}`, () => {
      failsWith();
      cy.mount(<Counter />, { [option]: 'x' });
      cy.then(() => note('root', root()));
    });
  }
  it('has these parts for who makes a mount', () => note('utils', Object.keys(utils).sort()));
  for (const name of ['cleanupStyles', 'injectStylesBeforeElement']) {
    (utils[name] ? it : it.skip)(`has ${name}`, () => {
      failsWith();
      utils[name]({}, document, document.body);
    });
  }
  it('gives unmount', () => {
    failsWith();
    cy.mount(<Counter />).then((given) => given.unmount());
  });
  (theMount.makeUnmountFn ? it : it.skip)('makes what takes it away', () => {
    cy.mount(<Counter />);
    cy.get('output').then(() => theMount.makeUnmountFn({ log: false }));
    cy.get('output').should('not.exist');
    cy.then(() => note('root', root()));
  });
  (theMount.createMount ? it : it.skip)('makes a mount', () => {
    theMount.createMount({ strict: true })(<Counter />);
    cy.get('output').should('have.text', '0');
    cy.then(() => note('root', root()));
  });
  const itMakes = theMount.makeMountFn ? it : it.skip;
  itMakes('makes a mount only with a render', () => {
    failsWith();
    theMount.makeMountFn('mount', <Counter />);
  });
  itMakes('makes a mount with a render of its own', () => {
    const calls = [];
    const own = {
      reactDom: ReactDom,
      render: (element, place, dom) => {
        calls.push(['render', place.hasAttribute('data-cy-root'), dom === ReactDom, element.key]);
        dom.render(element, place);
      },
      unmount: () => calls.push(['unmount']),
      cleanup: () => calls.push(['cleanup']),
    };
    theMount.makeMountFn('mount', <Counter name="made" />, {}, 'a key', own).then((given) => {
      note('given', Object.keys(given).sort());
      cy.get('button').click();
      given.rerender(<Counter name="made again" />);
    });
    cy.get('output').should('have.text', '1');
    cy.then(() => note('calls', [calls, root()]));
  });
  itMakes('leaves what it did not put there', () => {
    note('root', root());
    ReactDom.unmountComponentAtNode(document.querySelector('[data-cy-root]'));
  });

  it('refuses what is no component', () => {
    failsWith();
    cy.mount(undefined);
    cy.then(() => note('root', root()));
  });

  // With React 17 Cypress waits without an end before the test behind one that took the root away.
  const itHasRoot = isOld ? it.skip : it;
  itHasRoot('has its root in the page', () => {
    failsWith();
    document.querySelector('[data-cy-root]').removeAttribute('data-cy-root');
    cy.mount(<Counter />);
  });
  itHasRoot('has none in the next test', () => {
    note('roots', document.querySelectorAll('[data-cy-root]').length);
    document.querySelector('#around + div').setAttribute('data-cy-root', '');
  });
});

describe('the order of things', () => {
  beforeEach(() => { window.order.push('own beforeEach'); });
  it('mounts', () => { cy.mount(<Counter name="first" />); });
  it('mounts again', { retries: 1 }, () => {
    cy.mount(<Counter name="second" />).then(() => expect(Cypress.currentRetry).to.equal(1));
  });
  it('is asked', () => note('order', window.order.slice(window.order.lastIndexOf('first is there') - 3)));
});

describe('must fail', () => {
  // React 17 throws the error out of `render` too. Cypress then fails the hook behind the test and skips the rest of the file.
  const breaks = () => it('a component that breaks', () => { cy.mount(<Broken />); });
  if (!isOld) breaks();
  it('a component that breaks later', () => {
    cy.mount(<BrokenLater />);
    cy.wait(200);
  });
  it('a wrong count', () => {
    cy.mount(<Counter />);
    cy.get('button').click();
    cy.get('output').should('have.text', '2');
  });
  it('the test behind them runs', () => {
    note('root', root());
    cy.mount(<Counter />).get('output').should('have.text', '0');
  });
  if (isOld) breaks();
});
