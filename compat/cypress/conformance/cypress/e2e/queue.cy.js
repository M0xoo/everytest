describe('the queue', () => {
  it('runs commands after the code around them', () => {
    const order = [];
    cy.then(() => order.push('first command'));
    order.push('code');
    cy.then(() => {
      order.push('outer');
      cy.then(() => order.push('inner'));
      order.push('rest of outer');
    });
    cy.then(() => order.push('after outer'));
    cy.then(() => note('order', order));
  });

  it('gives what a callback returns', () => {
    cy.wrap(1).then((value) => value + 1).should('equal', 2);
    cy.wrap(1).then(() => {}).should('equal', 1);
    cy.wrap(1).then(() => undefined).then((value) => note('undefined keeps', value));
    cy.wrap(1).then(() => null).then((value) => note('null', value));
    cy.wrap(1).then(() => Promise.resolve('promised')).then((value) => note('promise', value));
    cy.wrap(1).then(() => { cy.wrap('last command'); }).then((value) => note('commands inside', value));
    cy.wrap(1).then(() => cy.wrap('chain')).then((value) => note('returned chain', value));
    cy.wrap(1).then(() => { cy.wrap('a'); cy.wrap('b').then(() => {}); }).then((value) => note('last of several', value));
  });

  it('refuses a value next to commands in a callback', () => {
    failsWith('synchronous');
    cy.then(() => {
      cy.wrap(1);
      return 'value';
    });
  });

  it('waits for what is wrapped', () => {
    cy.wrap(Promise.resolve(5)).then((value) => note('resolved', value));
    cy.wrap({ a: { b: 1 } }).its('a.b').should('eq', 1);
    cy.wrap(undefined).then((value) => note('undefined', value));
    cy.wrap(null).should('be.null');
  });

  it('fails with what a wrapped promise is rejected with', () => {
    failsWith('no luck');
    cy.wrap(Promise.reject(new Error('no luck')));
  });

  it('gives up on a promise that never ends', () => {
    failsWith('timed out');
    cy.wrap(new Promise(() => {}), { timeout: 100 });
  });

  it('gives up on a callback that never ends', () => {
    failsWith('timed out');
    cy.then({ timeout: 100 }, () => new Promise(() => {}));
  });

  it('starts a chain anew from cy', () => {
    cy.wrap('a').then(() => {
      cy.wrap('b');
    });
    cy.then((subject) => note('subject of cy.then', subject));
  });

  it('keeps chains apart', () => {
    const first = cy.wrap(1);
    const second = cy.wrap(2);
    first.then((value) => note('first', value));
    second.then((value) => note('second', value));
    first.then((value) => note('first again', value));
  });

  it('spreads', () => {
    cy.wrap([1, 2, 3]).spread((a, b, c) => note('spread', [a, b, c]));
  });

  it('refuses to spread what is no list', () => {
    failsWith('spread');
    cy.wrap(1).spread(() => {});
  });

  it('goes over a list', () => {
    cy.wrap([1, 2, 3]).each((value, index, list) => {
      note('each', [value, index, list.length]);
      if (index === 1) return false;
    }).then((list) => note('each gives', list));
    show('<ul><li>a</li><li>b</li></ul>');
    cy.get('li').each(($li, index) => {
      note('wrapped', [Boolean($li.jquery), $li.text(), index]);
      cy.wrap($li).should('be.visible');
    }).should('have.length', 2);
  });

  it('refuses to go over what is no list', () => {
    failsWith('each');
    cy.wrap(5).each(() => {});
  });

  it('may return a chain', () => cy.wrap(1).should('eq', 1));

  it('may return a promise without commands', () => Promise.resolve());

  it('may be async around commands', async () => {
    cy.wrap(1).should('eq', 1);
  });

  it('refuses a returned value next to commands', () => {
    failsWith('synchronous');
    cy.wrap(1);
    return 'value';
  });

  it('may use done without commands', (done) => {
    setTimeout(done, 10);
  });

  it('may use done with commands', (done) => {
    cy.wrap(1).then(() => done());
  });

  it('knows its own things', function () {
    note('title', this.test.title);
    note('current', Cypress.currentTest);
    note('is cy', [Cypress.isCy(cy), Cypress.isCy({}), Cypress.isCy(cy.wrap(1))]);
    note('spec', [Cypress.spec.name, Cypress.spec.relative]);
  });

  it('logs', () => {
    cy.log('said', { a: 1 }).then((value) => note('log gives', value));
    cy.wrap(1).log('x').then((value) => note('log after', value));
    const log = Cypress.log({ name: 'mine', message: 'hello', autoEnd: false });
    note('log can', [typeof log.set, typeof log.end, typeof log.snapshot, log.get('name'), log.get('message')]);
    log.end();
  });

  it('says when a command does not exist', () => {
    failsWith('not a function');
    cy.then(() => cy.doesNotExist());
  });

  it('says when a child stands alone', () => {
    failsWith('child');
    cy.then(() => cy.click());
  });

  it('waits a while', () => {
    let start;
    cy.then(() => (start = Date.now()));
    cy.wrap('kept').wait(120).then((value) => {
      note('kept', value);
      expect(Date.now() - start).to.be.within(110, 900);
    });
  });
});

describe('aliases', () => {
  before(() => {
    cy.wrap('from before').as('early');
  });
  beforeEach(function () {
    cy.wrap('again').as('each');
    this.plain = 'set';
  });

  it('are known as this', function () {
    note('this', [this.early, this.each, this.plain]);
    cy.wrap(3).as('three').then(function () {
      note('later', this.three);
    });
    cy.get('@three').should('eq', 3);
  });

  it('last for a test', function () {
    note('this', [this.early, this.each, this.three]);
  });

  it('look again', () => {
    show('<div id="a"><b>one</b></div>');
    cy.get('#a b').as('bold');
    cy.get('#a b').as('fixed', { type: 'static' });
    cy.get('#a').invoke('html', '<b>two</b>');
    cy.get('@bold').should('have.text', 'two');
    cy.get('@fixed').should('have.text', 'one');
  });

  it('hold what was found last', () => {
    show('<ul><li>a</li><li>b</li></ul>');
    cy.get('li').as('items').first().should('have.text', 'a');
    cy.get('@items').should('have.length', 2);
    cy.get('@items').eq(1).should('have.text', 'b');
    cy.wrap({ a: 1 }).as('thing').its('a').should('eq', 1);
    cy.get('@thing').should('deep.equal', { a: 1 });
  });

  it('must exist', () => {
    failsWith('@nobody');
    cy.get('@nobody');
  });

  it('need a name', () => {
    failsWith('as');
    cy.wrap(1).as('');
  });

  it('have words that are taken', () => {
    failsWith('reserved');
    cy.wrap(1).as('test');
  });
});

describe('an element goes on wrapped', () => {
  Cypress.Commands.add('sizeOf', { prevSubject: 'element' }, (subject) => cy.wrap([typeof subject.get, subject.length], { log: false }));
  Cypress.Commands.add('focusOnIt', (selector) => new Cypress.Promise((done) => setTimeout(done, 10)).then(() => cy.now('focus', cy.$$(selector))));

  it('from wrap and to a command', () => {
    show('<p class="a">1</p><p class="a">2</p>');
    cy.get('.a').then(($all) => { cy.wrap($all[0]).sizeOf().should('deep.equal', ['function', 1]); });
  });

  it('from a command that runs at once', () => {
    show('<input id="a">');
    cy.focusOnIt('#a').type('x').should('have.value', 'x');
  });
});

describe('a promise next to commands', () => {
  const kinds = {
    'of the browser': (work) => new Promise((done) => done(work())),
    'of Cypress': (work) => Cypress.Promise.try(work),
    'of an async function': async (work) => work(),
  };
  const inside = () => void cy.wrap('inside', { log: false });
  const works = {
    'with a value': () => (inside(), 'given'),
    'with null': () => (inside(), null),
    'with nothing': inside,
    'that gets them later': () => Cypress.Promise.delay(20).then(inside),
    'that gets them later, with a value': () => Cypress.Promise.delay(20).then(() => (inside(), 'given')),
  };
  Cypress.Commands.add('alone', (run) => run());
  Cypress.Commands.add('behindOne', { prevSubject: 'optional' }, (subject, run) => run());
  const hands = {
    'a command': (run) => cy.alone(run),
    'a command with a subject': (run) => cy.wrap('subject').behindOne(run),
    then: (run) => cy.wrap('subject').then(run),
  };
  for (const [hand, start] of Object.entries(hands)) {
    for (const [kind, promise] of Object.entries(kinds))
      for (const [what, work] of Object.entries(works))
        it(`${hand}, ${kind}, ${what}`, () => {
          start(() => promise(work)).then((value) => note('behind', value));
        });
    it(`${hand}, the order`, () => {
      const order = [];
      start(() => {
        cy.then(() => void order.push('inside'));
        return Cypress.Promise.delay(50).then(() => void order.push('promise'));
      });
      cy.then(() => note('order', [...order, 'behind']));
    });
    it(`${hand}, with an assertion behind`, () => {
      const seen = new Set();
      start(() => Cypress.Promise.try(works['with a value'])).should((value) => {
        seen.add(value);
      });
      cy.then(() => note('asked about', [...seen]));
    });
  }
});

describe('a promise that waits for commands', () => {
  const works = {
    'by giving them': async () => cy.wrap('inside', { log: false }),
    'for the last': () => new Promise((done) => cy.wrap('inside', { log: false }).then(done)),
    'and gives something else': () => new Cypress.Promise((done) => cy.wrap('inside', { log: false }).then(() => done('given'))),
    'of several': () => new Cypress.Promise((done) => {
      cy.wrap('first', { log: false });
      cy.wrap('second', { log: false }).then(() => cy.wrap('third', { log: false }).then(done));
    }),
    'one after another': async () => {
      const first = await cy.wrap('first', { log: false });
      note('first', first);
      const second = await cy.wrap('second', { log: false });
      note('second', second);
      return `${first} ${second}`;
    },
  };
  const isStuck = ['for the last', 'and gives something else', 'of several'];
  for (const [what, work] of Object.entries(works))
    it(what, () => {
      if (isStuck.includes(what)) cy.on('fail', (error) => note('failure', error.message.split('\n')[0]));
      cy.wrap('subject').then({ timeout: 200 }, work).then((value) => note('behind', value));
    });
});
