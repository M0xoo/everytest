// What commands hand on, and what is said of more than one element.
const kindOf = (value) => {
  if (value === undefined || value === null) return String(value);
  if (typeof value.jquery === 'string') return ['jQuery', value.length];
  if (value.nodeType) return ['node', value.nodeType];
  return Array.isArray(value) ? ['list', value.length] : [typeof value];
};
const TWO = '<p class="a">1</p><p class="a">2</p>';

describe('what is handed on', () => {
  Cypress.Commands.add('kind', { prevSubject: true }, (subject, name) => { note(name, kindOf(subject)); });
  Cypress.Commands.add('kindOfElement', { prevSubject: 'element' }, (subject, name) => { note(name, kindOf(subject)); });
  Cypress.Commands.add('focusNow', (selector) => cy.now('focus', cy.$$(selector)));
  Cypress.Commands.add('focusLater', (selector) => new Cypress.Promise((done) => setTimeout(done, 10)).then(() => cy.now('focus', cy.$$(selector))));
  Cypress.Commands.add('givesElement', (selector) => cy.$$(selector)[0]);

  it('an element that is wrapped', () => {
    show(TWO);
    cy.get('.a').then(($found) => {
      cy.wrap($found[0]).kind('to a command');
      cy.wrap($found[0]).kindOfElement('to a command for elements');
      cy.wrap($found[0]).then((given) => { note('to then', kindOf(given)); });
      cy.wrap($found[0]).should((given) => { note('to should', kindOf(given)); });
      cy.wrap($found[0]).should('have.class', 'a').and((given) => { note('to and', kindOf(given)); }).then((given) => { note('to then behind should', kindOf(given)); });
      cy.wrap($found.toArray()).then((given) => { note('a list', kindOf(given)); });
      cy.wrap($found.toArray()).should((given) => { note('a list to should', kindOf(given)); });
      cy.wrap([]).then((given) => { note('an empty list', kindOf(given)); });
      cy.wrap([$found[0], 1]).then((given) => { note('a mixed list', kindOf(given)); });
      cy.wrap(Promise.resolve($found[0])).then((given) => { note('a promise', kindOf(given)); });
      cy.wrap($found[0].ownerDocument).then((given) => { note('a document', kindOf(given)); });
      cy.wrap(null).then((given) => { note('null', kindOf(given)); });
    });
  });

  it('an element that a callback or a command gives', () => {
    show(TWO);
    cy.get('.a').then(($found) => $found[0]).then((given) => { note('then', kindOf(given)); });
    cy.get('.a').then(($found) => $found[0]).should((given) => { note('then to should', kindOf(given)); });
    cy.givesElement('.a').should((given) => { note('own command to should', kindOf(given)); });
    cy.get('.a').then(($found) => $found.toArray()).then((given) => { note('then with a list', kindOf(given)); });
    cy.get('.a').then(($found) => Promise.resolve($found[1])).then((given) => { note('then with a promise', kindOf(given)); });
    cy.get('.a').invoke('get', 0).then((given) => { note('invoke', kindOf(given)); });
    cy.get('.a').its(0).then((given) => { note('its', kindOf(given)); });
    cy.givesElement('.a').then((given) => { note('own command', kindOf(given)); });
    cy.document().its('body').then((given) => { note('body', kindOf(given)); });
  });

  it('a command that runs at once', () => {
    show('<input id="a"><input id="b">');
    cy.focusNow('#a').then((given) => { note('at once', kindOf(given)); });
    cy.focusLater('#b').type('x').should('have.value', 'x').then((given) => { note('later', kindOf(given)); });
    cy.then(async () => {
      const kinds = {};
      for (const [name, on] of [['focus', '#a'], ['blur', '#a']]) kinds[name] = kindOf(await cy.now(name, cy.$$(on)));
      note('now', kinds);
    });
  });
});

describe('an element as it is, handed to', () => {
  const bare = (selector) => cy.get(selector).its(0);
  const commands = {
    click: () => bare('#b').click(),
    dblclick: () => bare('#b').dblclick(),
    rightclick: () => bare('#b').rightclick(),
    type: () => bare('#i').type('x'),
    clear: () => bare('#i').clear(),
    focus: () => bare('#i').focus(),
    blur: () => { cy.get('#i').focus(); bare('#i').blur(); },
    check: () => bare('#c').check(),
    uncheck: () => bare('#on').uncheck(),
    select: () => bare('#s').select('2'),
    submit: () => bare('#f').submit(),
    trigger: () => bare('#b').trigger('own'),
    scrollIntoView: () => bare('#b').scrollIntoView(),
    scrollTo: () => { bare('#box').scrollTo('bottom'); cy.get('#box').invoke('scrollTop').then((top) => { note('scrolled', top > 0); }); },
    screenshot: () => bare('#b').screenshot('bare', { onAfterScreenshot: (_, { name }) => { note('picture', name); } }),
    selectFile: () => bare('#file').selectFile({ contents: Cypress.Buffer.from('x'), fileName: 'x.txt' }).then(($input) => { note('files', [...$input[0].files].map(({ name }) => name)); }),
    find: () => bare('#d').find('button').then((given) => { note('found', kindOf(given)); }),
    contains: () => bare('#d').contains('b').then((given) => { note('found', kindOf(given)); }),
    parent: () => bare('#b').parent().then((given) => { note('found', kindOf(given)); }),
    first: () => bare('#b').first().then((given) => { note('found', kindOf(given)); }),
    within: () => bare('#d').within(() => { cy.get('button').should('have.length', 1); }),
    'a command of the project': () => bare('#b').kind('to a command'),
    'a command of the project for elements': () => bare('#b').kindOfElement('to a command for elements'),
  };
  // The words of Cypress are those of its own code that breaks.
  const mayFail = () => cy.on('fail', () => { note('it', 'fails'); return false; });
  for (const [name, act] of Object.entries(commands)) {
    it(name, () => {
      mayFail();
      show('<div id="d"><button id="b">b</button></div><input id="i" value="i"><input id="c" type="checkbox"><input id="on" type="checkbox" checked><input id="file" type="file"><form id="f"></form><select id="s"><option>1</option><option>2</option></select><div id="box" style="height:20px;overflow:auto"><p style="height:90px">p</p></div><script>log = []; f.onsubmit = () => false; for (const type of ["click", "dblclick", "contextmenu", "focus", "input", "change", "blur", "submit", "own"]) addEventListener(type, (e) => log.push(type + " " + (e.target.id || e.target.nodeName)), true);</script>');
      act();
      cy.window().then((win) => { note('events', win.log); });
    });
  }
  it('click, behind wrap and should', () => {
    show('<button id="b" onclick="textContent = \'clicked\'">b</button>');
    mayFail();
    cy.get('#b').then(($found) => { cy.wrap($found[0]).should('be.visible').click(); });
    cy.get('#b').should('have.text', 'clicked');
  });
});

describe('more than one element', () => {
  const SEEN = '<p class="a">seen</p>';
  const HIDDEN = '<p class="a" style="display:none">hidden</p>';
  const LISTS = { 'both seen': SEEN + SEEN, 'the first hidden': HIDDEN + SEEN, 'the last hidden': SEEN + HIDDEN, 'both hidden': HIDDEN + HIDDEN };
  const holds = (say) => {
    try {
      say();
      return true;
    } catch {
      return false;
    }
  };
  for (const [name, body] of Object.entries(LISTS)) {
    it(name, () => {
      show(body);
      cy.get('.a').then(($found) => {
        note('said', {
          visible: holds(() => expect($found).to.be.visible),
          'not visible': holds(() => expect($found).not.to.be.visible),
          hidden: holds(() => expect($found).to.be.hidden),
          'not hidden': holds(() => expect($found).not.to.be.hidden),
          is: [$found.is(':visible'), $found.is(':hidden'), Cypress.dom.isVisible($found), Cypress.dom.isHidden($found)],
        });
      });
    });
  }

  it('says which one is hidden', () => {
    failsWith('visible');
    show(LISTS['both hidden']);
    cy.get('.a', { timeout: 100 }).should('be.visible');
  });
});

describe('a property', () => {
  it('that an element does not have', () => {
    show('<p id="a" hidden>x</p>');
    cy.get('#a').should('not.have.a.property', 'nothing');
    cy.get('#a').should('not.have.a.property', 'hidden');
    cy.get('#a').should('have.a.property', 'length');
  });

  it('that is not there, of an element that is not there', () => {
    show('');
    cy.on('fail', (error) => { note('failure', error.message); });
    cy.get('#none', { timeout: 100 }).should('not.have.a.property', 'hidden');
  });

  it('of nothing, in a callback', () => {
    show('');
    const seen = [];
    cy.on('fail', (error) => { note('failure', [error.message, seen]); });
    cy.get('#none', { timeout: 100 }).should(($none) => { seen[0] = $none.length; });
    cy.then(() => { note('passes', seen); });
  });

  it('of nothing, one of two about an element', () => {
    show('');
    cy.on('fail', (error) => { note('failure', error.message); });
    cy.get('#none', { timeout: 100 }).should('not.equal', 1).and('not.have.class', 'a');
  });

  it('of nothing, without a command', () => {
    const says = {};
    const none = Cypress.$('#none');
    for (const [chainer, wanted] of [['class', 'a'], ['attr', 'a'], ['text', 'a'], ['id', 'a']]) {
      try {
        expect(none).not.to.have[chainer](wanted);
        says[chainer] = 'holds';
      } catch (error) {
        says[chainer] = error.message;
      }
    }
    for (const chainer of ['visible', 'hidden', 'disabled', 'checked']) {
      try {
        expect(none).not.to.be[chainer];
        says[chainer] = 'holds';
      } catch (error) {
        says[chainer] = error.message;
      }
    }
    note('says', says);
  });

  const OF_NOTHING = [
    ['have.property', 'length'], ['have.property', 'length', 0], ['have.property', 'nothing'], ['not.have.property', 'nothing'], ['have.prop', 'hidden'], ['not.have.prop', 'hidden'],
    ['be.an', 'object'], ['not.be.an', 'array'], ['be.ok'], ['not.be.ok'], ['equal', 1], ['not.equal', 1], ['not.deep.equal', []], ['not.include', 'x'], ['not.contain', 'x'], ['be.empty'], ['not.be.empty'],
    ['satisfy', () => true], ['not.be.visible'], ['be.hidden'], ['not.have.class', 'a'], ['not.have.attr', 'a'], ['not.be.disabled'], ['not.contain.text', 'x'], ['not.match', '.a'],
  ];
  for (const [chainer, ...wanted] of OF_NOTHING) {
    it(`of nothing: ${chainer} ${wanted.join(', ')}`, () => {
      show('');
      cy.on('fail', (error) => { note('failure', error.message); });
      cy.get('#none', { timeout: 100 }).should(chainer, ...wanted);
      cy.then(() => { note('passes', true); });
    });
  }
});

describe('a button', () => {
  const EVENTS = ['keydown', 'keypress', 'keyup', 'click', 'focus', 'focusin', 'blur', 'focusout'];
  const page = (act) => `<button id="b">b</button><input id="i"><script>
    log = [];
    for (const type of ${JSON.stringify(EVENTS)}) window.addEventListener(type, (event) => {
      if (event.target !== window) log.push([type, event.target.id, event.key, event.charCode, event.keyCode, event.which, event.detail].join(' '));
    }, true);
    b.onclick = () => { ${act} };
  </script>`;
  const said = (name) => cy.window().then((win) => { note(name, win.log); });

  it('hears each key once', () => {
    show(page(''));
    cy.get('#b').focus().type('{enter}');
    cy.get('#b').type(' ');
    said('keys');
  });

  it('is disabled by its own press', () => {
    show(page('b.disabled = true'));
    cy.get('#b').click();
    cy.wait(100);
    said('press');
    cy.document().then((doc) => { note('focus', doc.activeElement.tagName); });
  });

  it('waits for a clock', () => {
    show(page('setTimeout(() => { document.title = "later"; }, 100)'));
    cy.get('#b').then(($b) => {
      cy.clock();
      cy.wrap($b).type(' ');
      cy.tick(200);
      cy.title().should('equal', 'later');
    });
  });
});

describe('a label', () => {
  it('passes a press on', () => {
    show('<label id="l">x<input id="r" type="radio"></label><script>log = []; r.onclick = (e) => log.push([e.detail, e.isTrusted, e.constructor.name, e.clientX > 0]);</script>');
    cy.get('#l').click('left').dblclick('left');
    cy.window().then((win) => { note('press', win.log); });
  });
});
