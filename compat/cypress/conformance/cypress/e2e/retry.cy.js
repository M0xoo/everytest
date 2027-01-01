const after = (ms, code) => `<script>setTimeout(() => { ${code} }, ${ms})</script>`;

describe('trying again', () => {
  it('waits for an element', () => {
    show(`<div id="a"></div>${after(200, 'a.innerHTML = "<p>here</p>"')}`);
    cy.get('#a p').should('have.text', 'here');
  });

  it('gives up on an element', () => {
    failsWith('Expected to find element: `.never`, but never found it.');
    show('');
    cy.get('.never', { timeout: 200 });
  });

  it('waits for an element to go', () => {
    show(`<p id="a">x</p>${after(200, 'a.remove()')}`);
    cy.get('#a').should('not.exist');
  });

  it('gives up on an element that stays', () => {
    failsWith('Expected');
    show('<p id="a">x</p>');
    cy.get('#a', { timeout: 200 }).should('not.exist');
  });

  it('asks the whole chain again', () => {
    show(`<ul id="a"><li><b>old</b></li></ul>${after(200, 'a.innerHTML = "<li></li><li><b>new</b></li>"')}`);
    cy.get('#a').find('li').last().find('b').should('have.text', 'new');
  });

  it('asks a callback again', () => {
    show(`<p id="a">1</p>${after(150, 'a.textContent = 2')}`);
    let turns = 0;
    cy.get('#a').should(($a) => {
      turns++;
      expect($a.text()).to.equal('2');
    }).then(() => expect(turns).to.be.greaterThan(1));
  });

  it('keeps every assertion true at once', () => {
    show(`<p id="a" class="x">1</p>${after(150, 'a.textContent = 2; a.className = "y"')}`);
    cy.get('#a').should('have.text', '2').and('have.class', 'y').and('be.visible');
  });

  it('does not ask an action again', () => {
    show('<button onclick="this.textContent = Number(this.textContent) + 1">0</button>');
    cy.get('button').click().should('have.text', '1');
    cy.get('button').click().click().should('have.text', '3');
  });

  it('does not ask a then again', () => {
    let turns = 0;
    failsWith('expected 1 to equal 2');
    cy.wrap({}).then(() => ++turns).should('equal', 2);
  });

  it('waits for what a then gave', () => {
    const late = {};
    setTimeout(() => (late.value = 'came'), 300);
    cy.wrap(null).then(() => late).should('have.property', 'value', 'came');
  });
  const soon = () => {
    const late = {};
    setTimeout(() => (late.value = 'came'), 300);
    return late;
  };
  const later = '<p id="a">x</p><script>setTimeout(() => { a.textContent = "y" }, 300)</script>';
  it('waits for an element that a then gave', () => {
    show(later);
    cy.get('#a').then(($a) => $a).should('have.text', 'y');
  });
  it('waits for an element behind a then that gave nothing', () => {
    show(later);
    cy.get('#a').then(() => {}).should('have.text', 'y');
  });
  it('waits for an element that a then asked for', () => {
    show(later);
    cy.then(() => cy.get('#a')).should('have.text', 'y');
  });
  it('waits for what a then wrapped', () => {
    cy.then(() => cy.wrap(soon())).should('have.property', 'value', 'came');
  });
  it('waits for what a then promised', () => {
    cy.then(() => Promise.resolve(soon())).should('have.property', 'value', 'came');
  });
  it('waits for a callback behind a then', () => {
    cy.then(soon).should((late) => expect(late.value).to.equal('came'));
  });
  it('waits with the second assertion behind a then', () => {
    cy.then(soon).should('be.an', 'object').and('have.property', 'value', 'came');
  });
  it('waits for what a spread gave', () => {
    cy.wrap([1]).spread(soon).should('have.property', 'value', 'came');
  });
  it('waits for what an each went over', () => {
    const late = [soon()];
    cy.wrap(late).each(() => {}).should((all) => expect(all[0].value).to.equal('came'));
  });
  it('waits for an element behind a within', () => {
    show(later);
    cy.get('#a').within(() => {}).should('have.text', 'y');
  });
  it('waits for an element behind a click', () => {
    show(later);
    cy.get('#a').click().should('have.text', 'y');
  });
  it('waits for what a command of its own gave', () => {
    Cypress.Commands.add('soon', soon);
    cy.soon().should('have.property', 'value', 'came');
  });
  it('waits for what an own command wrapped', () => {
    Cypress.Commands.add('soonWrapped', () => cy.wrap(soon()));
    cy.soonWrapped().should('have.property', 'value', 'came');
  });
  it('waits for what an own command gave to a child', () => {
    show(later);
    Cypress.Commands.add('same', { prevSubject: true }, ($a) => $a);
    cy.get('#a').same().should('have.text', 'y');
  });
  it('waits for an element behind a within with commands', () => {
    show(later);
    cy.get('#a').within(() => { cy.root(); }).should('have.text', 'y');
  });
  it('waits for a list behind an each with commands', () => {
    const late = [soon()];
    cy.wrap(late).each(() => { cy.wrap(1); }).should((all) => expect(all[0].value).to.equal('came'));
  });
  it('waits for an element behind a then with commands that gave nothing', () => {
    show(later);
    cy.get('#a').then(() => { cy.wrap(1); }).should('equal', 1);
  });
  it('gives what is promised to an assertion', () => {
    failsWith('');
    cy.wrap({ soon: () => Promise.resolve('p') }).invoke('soon').should('equal', 'p');
  });

  it('asks its and invoke again', () => {
    const thing = { count: 0, next() { return ++this.count; } };
    cy.wrap(thing).invoke('next').should('be.greaterThan', 2).then((value) => note('at least', value >= 3));
    const late = {};
    setTimeout(() => (late.value = 'came'), 100);
    cy.wrap(late).its('value').should('equal', 'came');
  });

  it('gives up on a property', () => {
    failsWith('its');
    cy.wrap({ a: 1 }).its('b', { timeout: 100 });
  });

  it('gives up on a property in between', () => {
    failsWith('its');
    cy.wrap({ a: {} }).its('a.b.c', { timeout: 100 });
  });

  it('gives up on a function', () => {
    failsWith('invoke');
    cy.wrap({ a: 1 }).invoke('a', { timeout: 100 });
  });

  it('may expect nothing of a property', () => {
    cy.wrap({ a: 1 }).its('b').should('be.undefined');
    cy.wrap({ a: 1 }).its('b').should('not.exist');
    cy.wrap({ a: null }).its('a').should('be.null');
  });

  it('gives its and invoke what they need', () => {
    cy.wrap([5, 6]).its(1).should('eq', 6);
    cy.wrap({ add: (a, b) => a + b }).invoke('add', 1, 2).should('eq', 3);
    cy.wrap({ deep: { up: (s) => s.toUpperCase() } }).invoke('deep.up', 'x').should('eq', 'X');
    cy.wrap({ soon: () => Promise.resolve('p') }).invoke('soon').then((value) => note('promise', value));
    cy.wrap([(n) => n * 2]).invoke(0, 4).should('eq', 8);
    show('<a href="/x" data-n="5" style="color: rgb(1, 2, 3)">link</a><input value="v">');
    cy.get('a').invoke('attr', 'href').should('eq', '/x');
    cy.get('a').invoke('text').should('match', /li/);
    cy.get('a').invoke('data', 'n').then((value) => note('data', value));
    cy.get('a').invoke('css', 'color').then((value) => note('css', value));
    cy.get('input').invoke('val').should('eq', 'v');
    cy.get('input').invoke('val', 'set').should('have.value', 'set');
    cy.get('a').its('length').should('eq', 1);
    cy.get('a').its(0).its('tagName').should('eq', 'A');
  });

  it('changes the subject with some assertions', () => {
    show('<a href="/x" data-n="5" class="c">link</a>');
    cy.get('a').should('have.attr', 'href').then((value) => note('have.attr', value));
    cy.get('a').should('have.attr', 'href', '/x').then((value) => note('have.attr with value', value));
    cy.get('a').should('have.attr', 'href').and('include', 'x');
    cy.get('a').should('have.prop', 'tagName').then((value) => note('have.prop', value));
    cy.get('a').should('have.css', 'display').then((value) => note('have.css', value));
    cy.get('a').should('have.data', 'n').then((value) => note('have.data', value));
    cy.get('a').should('have.class', 'c').then((value) => note('have.class', value));
    cy.wrap({ a: 1 }).should('have.property', 'a').then((value) => note('have.property', value));
    cy.wrap({ a: 1 }).should('have.property', 'a', 1).then((value) => note('have.property with value', value));
    cy.wrap([1, 2]).should('have.length', 2).then((value) => note('have.length', value));
  });

  it('ignores what a callback returns', () => {
    cy.wrap(1).should(() => 5).then((value) => note('kept', value));
  });

  it('refuses commands in a should', () => {
    failsWith('should');
    cy.wrap(1).should(() => {
      cy.wrap(2);
    });
  });

  it('refuses a chainer nobody knows', () => {
    failsWith('is not a valid', 'be.wonderful');
    cy.wrap(1).should('be.wonderful');
  });

  it('knows an empty list from no list', () => {
    show('<ul></ul>');
    cy.get('li').should('have.length', 0);
    cy.get('ul').find('li').should('not.exist');
  });

  it('says how many there were', () => {
    failsWith('Not enough elements found. Found `1`, expected `3`.');
    show('<p>x</p>');
    cy.get('p', { timeout: 100 }).should('have.length', 3);
  });

  it('says that there were too many', () => {
    failsWith('Too many elements found. Found `2`, expected `1`.');
    show('<p>x</p><p>y</p>');
    cy.get('p', { timeout: 100 }).should('have.length', 1);
  });

  it('says what a text was', () => {
    failsWith('expected');
    show('<p id="a" class="b c">x</p>');
    cy.get('p', { timeout: 100 }).should('have.text', 'y');
  });

  it('says when an element is gone from the page', () => {
    show('<p id="a">x</p><button onclick="a.remove()">go</button>');
    failsWith('');
    cy.get('#a').then(($a) => {
      cy.get('button').click();
      cy.wrap($a, { timeout: 100 }).click();
    });
  });

  it('has the time of the command before an assertion', () => {
    failsWith('300ms');
    show('<p>x</p>');
    cy.get('p', { timeout: 300 }).should('have.text', 'y');
  });

  it('asks earlier assertions again, or not', () => {
    show(`<ul id="a"><li>1</li></ul>${after(200, 'a.innerHTML = "<li>1</li><li class=new>2</li>"')}`);
    let first = 0;
    let second = 0;
    cy.get('#a').should(() => { first++; }).find('.new').should(() => { second++; }).then(() => note('first asked again', [first > 1, second > 1]));
  });

  it('reads a changed subject anew', () => {
    show(`<a id="a" href="/one">x</a>${after(200, 'a.setAttribute("href", "/two")')}`);
    cy.get('#a').should('have.attr', 'href').and('eq', '/two').then((value) => note('href', value));
  });

  it('starts from what an action gave', () => {
    let given = 0;
    show('<p id="a">x</p>');
    cy.get('#a').then(($a) => { given++; return $a; }).invoke('text').should('eq', 'x').then(() => note('given', given));
  });

  it('gives an element anew after an action', () => {
    show('<div id="a"><button onclick="a.innerHTML = \'<button>new</button>\'">old</button></div>');
    cy.get('#a button').click().should('have.text', 'new');
  });

  it('knows how long it tried', () => {
    failsWith('Timed out retrying after 250ms');
    show('');
    const start = Date.now();
    cy.on('fail', () => { note('time', Date.now() - start < 1500); });
    cy.get('.none', { timeout: 250 });
  });
});

describe('an assertion behind commands in a callback', () => {
  const body = `<p id="a">x</p><p id="b">b</p>${after(200, 'a.textContent = "y"')}`;
  const seen = [];
  const look = (value) => seen.push(value?.jquery ? `${value.attr('id')} ${value.text()}` : String(value));
  const looked = () => cy.then(() => note('seen', [seen[0], seen.at(-1), seen.length > 2]));
  Cypress.Commands.add('never', () => cy.get('.never', { timeout: 300 }));
  Cypress.Commands.add('neverSaid', () => { cy.get('.never', { timeout: 300 }); });
  Cypress.Commands.add('neverDeep', () => cy.never());
  Cypress.Commands.add('stays', () => cy.get('#a', { timeout: 300 }));
  Cypress.Commands.add('seenFirst', () => cy.get('#a').should('be.visible'));
  Cypress.Commands.add('pressed', () => cy.get('#a').click());
  Cypress.Commands.add('told', () => { cy.get('#a'); cy.log('told'); });
  Cypress.Commands.add('givesFirst', () => { const first = cy.get('#a'); cy.get('#b'); return first; });
  Cypress.Commands.add('inside', { prevSubject: 'element' }, ($a) => cy.wrap($a).find('.never', { timeout: 300 }));
  beforeEach(() => {
    seen.length = 0;
    show(body);
  });

  it('is about what an own command asks for', () => { cy.never().should('not.exist'); });
  it('is about what an own command asks for without giving it', () => { cy.neverSaid().should('not.exist'); });
  it('is about what an own command in another asks for', () => { cy.neverDeep().should('not.exist'); });
  it('is about what an own child command asks for', () => { cy.get('#a').inside().should('not.exist'); });
  it('counts what an own command asks for', () => { cy.never().should('have.length', 0).and('not.exist'); });
  it('is about what a then asks for', () => { cy.then(() => cy.get('.never', { timeout: 300 })).should('not.exist'); });
  it('is about what a then in a then asks for', () => { cy.then(() => cy.then(() => cy.get('.never', { timeout: 300 }))).should('not.exist'); });
  it('is about what a spread asks for', () => { cy.wrap([1]).spread(() => cy.get('.never', { timeout: 300 })).should('not.exist'); });
  it('is about what an each asks for', () => { cy.wrap([1]).each(() => { cy.get('.never', { timeout: 300 }); }).should('not.exist'); });
  it('is about what a within asks for', () => { cy.get('#a').within(() => { cy.get('.never', { timeout: 300 }); }).should('not.exist'); });
  it('does not hold for an element that is there', () => {
    failsWith('not to exist');
    cy.stays().should('not.exist');
  });
  it('is not about a chain that ended before', () => {
    failsWith('.never');
    cy.never().then(() => {}).should('not.exist');
  });
  it('comes after an assertion inside', () => { cy.seenFirst().should('have.text', 'y'); });
  it('comes after an action inside', () => { cy.pressed().should('have.text', 'y'); });
  it('gives on what it made', () => { cy.byId('a').should('have.attr', 'id').and('equal', 'a').then((id) => note('given', id)); });
  it('sees what an own command asks for', () => {
    cy.byId('a').should(($a) => { look($a); expect($a).to.have.text('y'); });
    looked();
  });
  it('sees what is behind a log', () => {
    cy.told().should(look).then((value) => note('given', value));
    looked();
  });
  it('sees what a command gives that is not its last', () => {
    cy.givesFirst().should(look).then((value) => note('given', value));
    looked();
  });
  it('sees what a within gives', () => {
    cy.get('#a').within(() => { cy.document(); }).should(look);
    looked();
  });
  it('sees what an each gives', () => {
    cy.wrap([1, 2]).each((one) => { cy.wrap(one * 10); }).should(look).then((value) => note('given', value));
    looked();
  });
  it('counts how often a then is looked at', () => {
    cy.then(() => { cy.wrap(5); }).should(look);
    cy.then(() => note('times', seen.length));
  });
});

describe('what comes behind nothing', () => {
  const shown = (name) => (value) => note(name, value && value.jquery ? ['jQuery', value.length] : [typeof value, value]);
  beforeEach(() => show('<p id="a">A</p>'));
  it('that should not be', () => {
    cy.get('.b').should('not.exist').then(shown('get'));
    cy.get('#a').find('.b').should('not.exist').then(shown('find'));
    cy.contains('B').should('not.exist').then(shown('contains'));
    cy.get('#a').children().should('not.exist').then(shown('children'));
    cy.get('.b').should('not.exist').should('not.exist').then(shown('again'));
    cy.focused().should('not.exist').then(shown('focused'));
  });
  it('that should not be seen either', () => {
    failsWith('never found it');
    cy.get('.b', { timeout: 100 }).should('not.exist').and('not.be.visible');
  });
  it('that should not be, with more behind it', () => {
    cy.get('.b').should('not.exist').and(shown('a function')).then(shown('behind it'));
  });
  it('that should not be and has a length', () => {
    failsWith('never found it');
    cy.get('.b', { timeout: 100 }).should('not.exist').and('have.length', 0);
  });
  it('that has no length', () => {
    cy.get('.b').should('have.length', 0).then(shown('length'));
    cy.get('.b').should('have.length', 0).and('not.exist').then(shown('length, then not there'));
    cy.get('.b').should(() => {}).then(shown('a function'));
  });
  it('that goes away', () => {
    cy.get('#a').then(($a) => setTimeout(() => $a.remove(), 100));
    cy.get('#a').should('not.exist').then(shown('gone'));
  });
  it('that an action left', () => {
    cy.get('#a').invoke('remove').should('not.exist').then(shown('removed'));
  });
  it('that is no element', () => {
    cy.wrap(null).should('not.exist').then(shown('null'));
    cy.wrap({ a: 1 }).its('b').should('not.exist').then(shown('its'));
  });
  it('with a name', () => {
    cy.get('.b').should('not.exist').as('b');
    cy.get('@b').should('not.exist').then(shown('alias'));
  });
  it('that an event goes to', () => {
    failsWith('requires');
    cy.wrap('text').trigger('click', { timeout: 100 });
  });
});

describe('a cookie that comes late', () => {
  it('is waited for, or not', () => {
    show('<p>x</p>');
    cy.on('fail', (error) => { note('failure', error.message); return false; });
    cy.window().then((win) => { setTimeout(() => { win.document.cookie = 'late=1'; }, 400); });
    cy.getCookie('late').should('exist').then(() => note('there', true));
  });
});
