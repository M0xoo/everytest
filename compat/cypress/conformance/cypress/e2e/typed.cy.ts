import type { Shape } from '../support/shapes';
import { Side, area } from '../support/shapes';
import data from '../fixtures/user.json';

const { readable } = require('../support/readable');

declare global {
  namespace Cypress {
    interface Chainable {
      byId(id: string): Chainable<JQuery<HTMLElement>>;
    }
  }
}

class Page {
  private readonly path = '/html?body=typed';
  constructor(public name: string) {}
  open(): this {
    cy.visit(this.path);
    return this;
  }
}

describe('TypeScript', () => {
  it('is understood', () => {
    const shape: Shape = { width: 2, height: 3 as number };
    note('area', area(shape));
    note('enum', [Side.Left, Side[1]]);
    note('json', data.name);
    note('readable', readable('x'));
    const page = new Page('p').open();
    note('name', page!.name);
    cy.contains<HTMLBodyElement>('typed').should('be.visible');
  });
  it('imports later', () => {
    cy.wrap(import('../support/shapes')).its('area').should('be.a', 'function');
  });
});
