// Some of these must fail, in the same way in both.
describe('errors of the application', () => {
  it('fails: a script throws while the page loads', () => {
    show('<script>throw new Error("broken page")</script>');
  });

  it('fails: a click throws', () => {
    show('<button onclick="missing()">x</button>');
    cy.get('button').click();
    cy.wait(50);
  });

  it('fails: a timer throws while a command runs', () => {
    show('<script>setTimeout(() => { throw new TypeError("in a timer") }, 50)</script>');
    cy.wait(300);
  });

  it('fails: a promise is rejected', () => {
    show('<script>setTimeout(() => Promise.reject(new Error("rejected")), 50)</script>');
    cy.wait(300);
  });

  it('are told to the test', () => {
    cy.on('uncaught:exception', (error, runnable, promise) => {
      note('told', [error.name, error.message.split('\n')[0], runnable.title, Boolean(promise)]);
      return false;
    });
    show('<script>setTimeout(() => { throw new Error("one") }, 10); setTimeout(() => Promise.reject(new Error("two")), 30)</script>');
    cy.wait(150);
  });

  it('fails: a listener that does not return false', () => {
    cy.on('uncaught:exception', () => {});
    show('<script>throw new Error("still")</script>');
  });

  it('fails: a listener that throws', () => {
    cy.on('uncaught:exception', () => { throw new Error('from the listener'); });
    show('<script>throw new Error("still")</script>');
  });

  it('do not come from console.error or a missing file', () => {
    show('<img src="/nothing.png"><script>console.error("only said")</script>');
    cy.get('img').should('exist');
  });

  it('are caught with window.onerror too', () => {
    cy.on('uncaught:exception', () => false);
    show('<p id="p"></p><script>window.onerror = (m) => { p.textContent = m }; setTimeout(() => { throw new Error("seen") }, 10)</script>');
    cy.get('#p').invoke('text').should('include', 'seen').then((text) => note('onerror', text));
  });
});

describe('errors of the test', () => {
  it('fails: the test throws', () => {
    throw new Error('at once');
  });
  it('fails: a callback throws', () => {
    cy.then(() => { throw new TypeError('in a callback'); });
  });
  it('fails: an assertion', () => {
    expect({ a: 1, b: [1] }).to.deep.equal({ a: 2, b: [1] });
  });
  it('fails: a rejected promise', () => Promise.reject(new Error('promised')));
  it('fails: a timer of the test throws', () => {
    setTimeout(() => { throw new Error('late'); }, 20);
    cy.wait(200);
  });
  it('fails: a promise nobody waits for', () => {
    setTimeout(() => Promise.reject(new Error('nobody waits')), 20);
    cy.wait(200);
  });
  it('fails: done with an error', (done) => {
    done(new Error('done badly'));
  });
  it('fails: done never called', function (done) {
    this.timeout(200);
    void done;
  });
  it('fails: a string is thrown', () => {
    throw 'only text';
  });
  it('stops at the first one', () => {
    const order = [];
    cy.on('fail', (error) => {
      note('order', [...order, error.message]);
      return false;
    });
    cy.then(() => order.push('before'));
    cy.then(() => { throw new Error('here'); });
    cy.then(() => order.push('after'));
  });
  it('fails: a fail listener that throws', () => {
    cy.on('fail', (error) => { throw new Error(`changed: ${error.message}`); });
    cy.then(() => { throw new Error('here'); });
  });
});

const hooks = [];
describe('order of hooks', () => {
  before(() => hooks.push('before'));
  beforeEach(() => hooks.push('beforeEach 1'));
  beforeEach(() => hooks.push('beforeEach 2'));
  afterEach(() => hooks.push('afterEach'));
  after(() => hooks.push('after'));
  it('first', () => hooks.push('first'));
  describe('inside', () => {
    before(() => hooks.push('inner before'));
    beforeEach(() => hooks.push('inner beforeEach'));
    afterEach(() => hooks.push('inner afterEach'));
    after(() => hooks.push('inner after'));
    it('second', () => hooks.push('second'));
  });
  it('third', () => hooks.push('third'));
});
describe('the order was', () => {
  it('this', () => note('hooks', hooks));
});

describe('a beforeEach that fails', () => {
  let ran = 0;
  beforeEach(() => {
    ran++;
    cy.then(() => { throw new Error('in beforeEach'); });
  });
  it('fails the first test', () => {});
  it('leaves the second out', () => {});
  after(() => expect(ran).to.equal(1));
});

describe('a before that fails', () => {
  before(() => { throw new Error('in before'); });
  it('fails the first test', () => {});
  describe('deeper', () => {
    it('leaves this out', () => {});
  });
});

describe('an afterEach that fails', () => {
  afterEach(() => { throw new Error('in afterEach'); });
  it('fails the first test', () => {});
  it('leaves the second out', () => {});
});

describe('an after that fails', () => {
  after(() => { throw new Error('in after'); });
  it('passes', () => {});
  it('fails the last test', () => {});
});

describe('after all that', () => {
  it('goes on', () => {});
});

describe('skipping', () => {
  it.skip('is skipped', () => {});
  it('has no body');
  it('skips itself', function () {
    this.skip();
  });
  xit('is skipped by x', () => {});
  describe.skip('a whole block', () => {
    it('is skipped', () => {});
  });
  context('context', () => {
    specify('specify', () => {});
  });
});

describe('trying a test again', { retries: 2 }, () => {
  let turn = 0;
  const befores = [];
  before(() => befores.push('before'));
  beforeEach(() => befores.push('beforeEach'));
  it('passes the third time', () => {
    turn++;
    note('turn', [turn, Cypress.currentRetry]);
    expect(turn).to.equal(3);
  });
  it('fails: every time', { retries: 1 }, () => {
    throw new Error('always');
  });
  it('ran the hooks', () => note('hooks', befores));
});
