// What plugins hear about each command: `log:added` and `log:changed`.

const FIELDS = ['command', 'displayName', 'text', 'type', 'event', 'instrument', 'alias', 'aliasType', 'referencesAlias', 'ended', 'state', 'visible', 'numElements', 'groupLevel', 'selector'];
// What has a name and a message is taken for an error by `note`.
const shape = ({ name: command, message: text, ...given }) => Object.fromEntries(Object.entries({ command, text, ...given }).sort().filter(([name, value]) => FIELDS.includes(name) && value !== undefined).map(([name, value]) => [name, typeof value === 'function' ? 'function' : value]));
/** Everything said while a test runs, each entry with how it began and how it ended. */
const listen = () => {
  const entries = new Map();
  cy.on('log:added', (given) => entries.set(given.id, { added: shape(given), last: null, changes: 0 }));
  cy.on('log:changed', (given) => {
    const entry = entries.get(given.id);
    if (!entry) return;
    entry.last = shape(given);
    entry.changes++;
  });
  // Cypress tells of changes a little later, so only what is so in the end is looked at, and where a failed test ends nothing of it.
  return (isOver = true) => [...entries.values()].map(({ added: { state, ended, ...added }, last }) => (isOver ? [added, last?.state ?? state, last?.numElements ?? added.numElements ?? null] : [added]));
};
const PAGE = '<div id="a" class="one">A <b>b</b></div><input id="i"><input id="c" type="checkbox"><select id="s"><option>x</option><option>y</option></select><button id="b">Press</button><form id="f"></form><p class="p">1</p><p class="p">2</p>';

describe('the log', () => {
  const says = (title, run) => it(title, () => {
    show(PAGE);
    cy.then(() => {
      const heard = listen();
      run();
      cy.wait(50, { log: false }).then(() => note('entries', heard()));
    });
  });
  says('finding', () => {
    cy.get('#a');
    cy.get('.p');
    cy.get('#a').find('b');
    cy.get('#a', { timeout: 500 });
    cy.contains('Press');
    cy.contains('div', 'A');
    cy.contains(/press/i);
    cy.get('#a').contains('b');
    cy.get('.p').first();
    cy.get('.p').eq(1);
    cy.get('.p').filter('.p');
    cy.get('b').parent();
    cy.get('b').closest('div');
    cy.get('#a').children('b');
    cy.root();
    cy.title();
    cy.url();
    cy.hash();
    cy.location('pathname');
    cy.location();
    cy.document();
    cy.window();
    cy.focused().should('not.exist');
  });
  says('without the log', () => {
    cy.get('#a', { log: false }).find('b', { log: false });
    cy.get('#b').click({ log: false });
    cy.wrap(1, { log: false }).should('eq', 1);
  });
  says('values', () => {
    cy.wrap(1);
    cy.wrap('text');
    cy.wrap({ a: 1 });
    cy.wrap({ a: 1, b: 2, c: 3 });
    cy.wrap([1, 2]);
    cy.wrap(null);
    cy.wrap(() => {});
    cy.wrap({ a: 1 }).its('a');
    cy.wrap({ a: () => 1 }).invoke('a');
    cy.wrap({ a: (...given) => given.length }).invoke('a', 1, 'x');
    cy.get('#a').invoke('text');
    cy.wrap([1]).then(() => 2);
    cy.wrap([1]).each(() => {});
    cy.wrap([1, 2]).spread(() => {});
    cy.log('words');
    cy.log('words', 1, { a: 1 });
    cy.wait(1);
  });
  says('actions', () => {
    cy.get('#b').click();
    cy.get('#b').click({ force: true });
    cy.get('#b').click('topLeft');
    cy.get('#b').click(1, 2);
    cy.get('#b').dblclick();
    cy.get('#b').rightclick();
    cy.get('.p').click({ multiple: true });
    cy.get('#i').type('abc');
    cy.get('#i').type('{enter}', { delay: 0 });
    cy.get('#i').clear();
    cy.get('#c').check();
    cy.get('#c').uncheck();
    cy.get('#s').select('y');
    cy.get('#s').select(['x'], { force: true });
    cy.get('#i').focus().blur();
    cy.get('#a').trigger('mouseover');
    cy.get('#a').scrollIntoView();
    cy.scrollTo(0, 0, { ensureScrollable: false });
  });
  says('a file', () => { cy.get('#i').selectFile({ contents: Cypress.Buffer.from('x'), fileName: 'x.txt' }, { force: true, action: 'drag-drop' }); });
  says('a form that is sent', () => { cy.get('#f').submit(); });
  says('assertions', () => {
    cy.get('#a').should('exist');
    cy.get('#a').should('have.class', 'one').and('be.visible');
    cy.get('.none').should('not.exist');
    cy.get('#a').should(($a) => { expect($a).to.have.length(1); });
    cy.wrap(1).should('eq', 1).and('be.a', 'number');
    cy.wrap({ a: 1 }).should('deep.equal', { a: 1 });
    cy.then(() => { expect(1, 'one').to.equal(1); expect({ a: 1 }).to.have.property('a', 1); assert.isTrue(true); });
  });
  says('more assertions', () => {
    cy.get('#a').should('have.text', 'A b').and('contain', 'b').and('not.have.class', 'two').and('have.attr', 'id', 'a');
    cy.get('#a').invoke('text').should('include', 'b').and('not.be.empty').and('match', /^A/);
    cy.get('.p').should('have.length', 2).and('have.length.gt', 1);
    cy.wrap([1, 2]).should('have.length', 2).and('include', 1);
    cy.wrap({ a: 1 }).should('have.property', 'a', 1);
    cy.wrap(() => {}).should('not.throw');
    cy.wrap({ a: 1, b: 2 }).should('have.property', 'a').and('be.gt', 0);
    cy.then(() => { expect(null).to.be.null; expect([1]).to.deep.include(1); expect(() => {}).not.to.throw(); assert.equal(1, 1, 'why'); expect([1, 2]).to.have.length(2); expect([1, 2]).to.have.length.above(1); });
  });
  says('quotes', () => { cy.wrap("it's 'so'").should('eq', "it's 'so'"); });
  says('an unnamed double', () => {
    const one = { a: () => 1 };
    cy.stub(one, 'a');
    const alone = cy.stub();
    const spy = cy.spy();
    cy.then(() => { one.a(3, 'x', { a: 1 }, [1], null); alone(1); spy(); });
  });
  says('names', () => {
    cy.get('#a').as('div');
    cy.get('@div');
    cy.wrap(1).as('one');
    cy.get('@one');
    cy.get('@div').find('b');
  });
  says('the browser', () => {
    cy.viewport(400, 300);
    cy.viewport('iphone-6');
    cy.setCookie('a', '1');
    cy.getCookie('a');
    cy.getCookies();
    cy.clearCookie('a');
    cy.clearCookies();
    cy.clearLocalStorage();
    cy.getAllLocalStorage();
    cy.clearAllSessionStorage();
    cy.reload();
    cy.visit('/html?body=x');
    cy.go('back');
  });
  says('the network', () => {
    cy.intercept('/html*', { body: 'x' }).as('page');
    cy.intercept('GET', '/nowhere', (req) => req.reply('x'));
    cy.request('/html?body=x');
    cy.request('POST', '/html?body=x', { a: 1 });
  });
  says('a request of the page', () => {
    cy.intercept('/html*', { body: 'x' }).as('page');
    cy.window().then((window) => window.fetch('/html?body=y'));
    cy.wait('@page');
    cy.get('@page');
    cy.get('@page.all');
  });
  says('doubles and time', () => {
    const one = { a: () => 1 };
    cy.stub(one, 'a').as('a').returns(2);
    cy.spy().as('b');
    cy.stub();
    cy.then(() => one.a(3));
    cy.get('@a').should('have.been.calledWith', 3);
    cy.clock();
    cy.tick(10);
    cy.clock().invoke('restore');
  });
  says('Node', () => {
    cy.task('double', 2);
    cy.task('nil');
    cy.fixture('user.json');
    cy.readFile('package.json').its('private');
    cy.writeFile('cypress/written/log.txt', 'x');
    cy.screenshot('log', { capture: 'viewport' });
  });
  says('inside others', () => {
    cy.get('#a').within(() => { cy.get('b'); });
    cy.get('.p').each(($p) => { cy.wrap($p).should('be.visible'); });
    cy.wrap(1).then(() => { cy.get('#a'); });
    Cypress.log({ name: 'mine', message: 'words', displayName: 'MINE' });
    Cypress.log({ name: 'mine', message: ['a', 1], groupStart: true });
    Cypress.log({ groupEnd: true, emitOnly: true });
  });
  says('a session', () => { cy.session('log', () => { cy.setCookie('s', '1'); }); });
  it('with an own command', () => {
    Cypress.Commands.add('logged', (words) => { cy.get('#a'); return cy.log(words); });
    Cypress.Commands.add('quiet', { prevSubject: true }, (subject) => cy.wrap(subject, { log: false }));
    show(PAGE);
    cy.then(() => {
      const heard = listen();
      cy.logged('words');
      cy.get('#a').quiet();
      cy.wait(50, { log: false }).then(() => note('entries', heard()));
    });
  });
  for (const [title, run] of Object.entries({
    'a query': () => cy.get('.none', { timeout: 50 }),
    'an assertion': () => cy.get('#a', { timeout: 50 }).should('have.class', 'two'),
    'an action': () => cy.get('.p').click(),
    'a then': () => cy.then(() => { throw new Error('mine'); }),
    'a task': () => cy.task('breaks'),
    'an expect': () => cy.then(() => { expect(1).to.equal(2); }),
  })) {
    it(`that fails: ${title}`, () => {
      show(PAGE);
      cy.then(() => {
        const heard = listen();
        cy.on('fail', () => { note('entries', heard(false)); return false; });
        run();
      });
    });
  }
  it('has these fields', () => {
    show(PAGE);
    cy.then(() => {
      let first;
      let last;
      cy.on('log:added', (given, log) => { first ??= [Object.keys(given).sort(), typeof given.id, typeof given.consoleProps, typeof log?.get, log?.get('name')]; });
      cy.on('log:changed', (given) => { last ??= Object.keys(given).sort(); });
      cy.get('#a');
      cy.wait(50, { log: false }).then(() => note('fields', [first, last]));
    });
  });
});
