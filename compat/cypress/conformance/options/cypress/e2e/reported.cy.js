// What a reporter is told of each way that a test can end.
it('without a suite', () => {});

describe('outer', () => {
  before(() => {});
  beforeEach(() => {});
  afterEach(() => {});
  after(() => {});
  it('passes', () => { cy.wrap(1).should('eq', 1); });
  it('fails', () => { expect({ a: 1 }).to.deep.equal({ a: 2 }); });
  it('fails in a command', () => { cy.wrap(1, { timeout: 50 }).should('eq', 2); });
  it('has no body');
  it.skip('is skipped', () => {});
  it('is skipped while it runs', function () { this.skip(); });
  describe('inner', { retries: 1 }, () => {
    let tries = 0;
    it('passes at the second try', () => { expect(++tries).to.equal(2); });
    it('fails twice', () => { expect(1).to.equal(2); });
  });
});

describe('a beforeEach that fails', () => {
  beforeEach(() => { throw new Error('before each'); });
  it('first', () => {});
  it('second', () => {});
  it.skip('third', () => {});
});

describe('an after behind skipped tests alone', () => {
  after(() => { throw new Error('after all'); });
  it.skip('only', () => {});
});

describe('a before in front of skipped tests alone', () => {
  before(() => { throw new Error('before all'); });
  it.skip('only', () => {});
});

describe('hooks around an empty test', () => {
  before(() => { throw new Error('before all'); });
  it('has no body');
  it('first', () => {});
});

describe('an after around skipped tests', () => {
  after(() => { throw new Error('after all'); });
  it('first', () => {});
  describe('all skipped', () => {
    it.skip('inner', () => {});
  });
});

describe('an after that fails', () => {
  after(() => { throw new Error('after all'); });
  it('first', () => {});
  it('last', () => {});
});

describe('hooks in front of and behind a skipped suite', () => {
  before(() => console.log('before'));
  after(() => { throw new Error('after all'); });
  describe.skip('skipped', () => {
    before(() => { throw new Error('before all'); });
    after(() => { throw new Error('after all'); });
    it('only', () => {});
  });
});

describe('a before that fails', () => {
  before(() => { throw new Error('before all'); });
  it('first', () => {});
  it.skip('second', () => {});
  it('third', () => {});
});

describe('an after behind a skipped test', () => {
  after(() => { throw new Error('after all'); });
  it('first', () => {});
  it.skip('last', () => {});
});

describe('an afterEach that fails', () => {
  afterEach(() => { throw new Error('after each'); });
  it('first', () => {});
  it('second', () => {});
});

describe('nothing in it', () => {});
