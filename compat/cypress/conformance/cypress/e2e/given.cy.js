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

  it('says the same click for a key as for a press', () => {
    show(`<div id="d"><button id="b" type="button">b</button><button id="s">s</button><a id="a" href="#x">a</a><input id="c" type="checkbox"><input id="r" type="radio"><input id="p" type="button" value="p"></div><script>
      log = [];
      const say = (where) => (event) => log.push([where, event.target.id, event.constructor.name, event.isTrusted, event.bubbles, event.cancelable, event.composed, event.detail, event.button, event.buttons, event.clientX > 0, event.view === window].join(' '));
      window.addEventListener('click', say('first'), true);
      document.addEventListener('click', say('last'));
    </script>`);
    for (const id of ['b', 's', 'a', 'c', 'r', 'p']) for (const [name, key] of [['enter', '{enter}'], ['space', ' ']]) {
      cy.get(`#${id}`).focus().type(key);
      cy.window().then((win) => { note(`${name} on ${id}`, win.log.splice(0)); });
    }
  });

  it('keeps the focus where its press leaves it', () => {
    const acts = {
      'is disabled': 'b.disabled = true',
      'is disabled and asks for the focus': 'b.disabled = true; b.focus()',
      'is disabled and asks soon': 'b.disabled = true; Promise.resolve().then(() => b.focus())',
      'is disabled and asks later': 'b.disabled = true; setTimeout(() => b.focus(), 50)',
      'is hidden and asks for the focus': 'b.style.display = "none"; b.focus()',
      'is hidden and asks later': 'b.style.display = "none"; setTimeout(() => b.focus(), 50)',
      'comes anew': 'b.outerHTML = b.outerHTML',
      'moves': 'document.body.append(b)',
    };
    for (const type of ['mousedown', 'click']) for (const [name, act] of Object.entries(acts)) {
      show(page('').replace('</script>', `b.on${type} = () => { ${act} };</script>`));
      cy.get('#i').focus();
      cy.get('#b').click();
      cy.wait(150);
      said(`${name}, ${type}`);
      cy.document().then((doc) => { note('focus', doc.activeElement.tagName); });
    }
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

describe('a field that was typed into', () => {
  const PAGE = `<input id="i"><input id="j"><button id="b">b</button><script>
    log = [];
    for (const type of ['change', 'blur', 'focusout', 'focus', 'focusin']) window.addEventListener(type, (event) => {
      if (event.target !== window) log.push([type, event.target.id, event.isTrusted].join(' '));
    }, true);
  </script>`;
  const leaves = {
    'goes': (win) => win.i.remove(),
    'goes with all around it': (win) => { win.document.body.innerHTML = ''; },
    'is replaced': (win) => { win.i.outerHTML = '<input id="i">'; },
    'moves': (win) => win.document.body.append(win.i),
    'is hidden': (win) => { win.i.style.display = 'none'; },
    'is disabled': (win) => { win.i.disabled = true; },
    'loses the focus': (win) => win.i.blur(),
    'loses it to another': (win) => win.j.focus(),
    'gets a text of the page': (win) => { win.i.value = 'page'; win.i.blur(); },
  };
  for (const [name, leave] of Object.entries(leaves)) {
    it(name, () => {
      show(PAGE);
      cy.get('#i').type('ab');
      cy.window().then((win) => { win.log.splice(0); leave(win); });
      cy.wait(100);
      cy.window().then((win) => { note('events', win.log); });
    });
  }

  it('gets the focus again', () => {
    show(PAGE);
    cy.get('#i').type('ab');
    cy.window().then((win) => { win.log.splice(0); });
    cy.get('#i').focus();
    cy.get('#i').type('c');
    cy.get('#i').click();
    cy.get('#i').blur();
    cy.window().then((win) => { note('events', win.log); });
  });

  it('sends its form', () => {
    const say = `for (const type of ['click', 'submit']) document.addEventListener(type, (event) => {
      log.push(['last', type, event.target.id, event.constructor.name, event.isTrusted, event.bubbles, event.cancelable, event.detail, event.submitter?.id].join(' '));
      if (type === 'submit') event.preventDefault();
    });`;
    show(`<form id="f"><input id="i"><button id="s">s</button></form><form id="g"><input id="k"></form>${PAGE.slice(PAGE.indexOf('<script>')).replace('</script>', `f.addEventListener('click', (event) => log.push('form ' + event.target.id), true); ${say}</script>`)}`);
    cy.get('#i').type('ab{enter}');
    cy.window().then((win) => { note('by its button', win.log.splice(0)); });
    cy.get('#k').type('ab{enter}');
    cy.window().then((win) => { note('without one', win.log.splice(0)); });
    cy.get('#s').focus().type('{enter}');
    cy.window().then((win) => { note('by the button', win.log.splice(0)); });
  });

  if (Number.parseInt(Cypress.version, 10) >= 15) {
    it('is left with the Tab key', () => {
      show(PAGE);
      cy.get('#i').type('ab');
      cy.window().then((win) => { win.log.splice(0); });
      cy.press('Tab');
      cy.window().then((win) => { note('events', win.log); });
    });
  }

  it('goes when something else is pressed', () => {
    show(PAGE.replace('</script>', 'b.onclick = () => i.remove();</script>').replace('<button', '<button onmousedown="event.preventDefault()"'));
    cy.get('#i').type('ab');
    cy.window().then((win) => { win.log.splice(0); });
    cy.get('#b').click();
    cy.window().then((win) => { note('events', win.log); });
  });
});

describe('what a press and a key say', () => {
  const PAGE = `<input id="i"><textarea id="t"></textarea><button id="b">b</button><div id="e" contenteditable>e</div><script>
    log = [];
    for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dblclick', 'contextmenu', 'keydown', 'keypress', 'beforeinput', 'textInput', 'input', 'keyup']) window.addEventListener(type, (event) => {
      if (event.target !== window) log.push([type, event.constructor.name, event.target.id, event.data, event.inputType, event.detail, event.pointerType].join(' '));
    }, true);
  </script>`;
  const ways = {
    click: () => cy.get('#b').click(),
    'click by force': () => cy.get('#b').click({ force: true }),
    dblclick: () => cy.get('#b').dblclick(),
    rightclick: () => cy.get('#b').rightclick(),
    check: () => cy.get('#b').invoke('replaceWith', '<input id="c" type="checkbox">').then(() => cy.get('#c').check()),
    'a field': () => cy.get('#i').type('a{backspace}{del}'),
    'a text area': () => cy.get('#t').type('a{enter}b{backspace}'),
    'an editor': () => cy.get('#e').type('a{enter}b{backspace}'),
  };
  for (const [name, act] of Object.entries(ways)) {
    it(name, () => {
      show(PAGE);
      act();
      cy.window().then((win) => { note('events', win.log); note('editor', win.e.innerHTML); });
    });
  }
});

describe('a list', () => {
  for (const name of ['click', 'dblclick', 'rightclick']) {
    it(`takes no ${name}`, () => {
      failsWith('<select>');
      show('<select id="s"><option>1</option></select>');
      cy.get('#s')[name]();
    });
  }
});

describe('typing by force', () => {
  const FIELDS = {
    'a field that is disabled': '<input id="i" value="v" disabled>',
    'a text area that is disabled': '<textarea id="i" disabled>v</textarea>',
    'a field that only shows': '<input id="i" value="v" readonly>',
    'a field in a fieldset that is disabled': '<fieldset disabled><input id="i" value="v"></fieldset>',
    'a field that is hidden': '<input id="i" value="v" style="display: none">',
    'a disabled field in what can have the focus': '<div id="d" tabindex="0"><input id="i" value="v" disabled></div>',
  };
  for (const [name, field] of Object.entries(FIELDS)) {
    it(name, () => {
      show(`<input id="j">${field}<script>
        log = [];
        for (const type of ['pointerdown', 'mousedown', 'click', 'focus', 'blur', 'keydown', 'keypress', 'beforeinput', 'textInput', 'input', 'keyup', 'change']) window.addEventListener(type, (event) => {
          if (event.target !== window) log.push([type, event.target.id || event.target.localName, event.key, event.target.value].join(' '));
        }, true);
      </script>`);
      cy.get('#j').focus();
      cy.get('#i').type('ab{backspace}{enter}', { force: true });
      cy.get('#i').then(($i) => { note('value', $i.val()); });
      cy.document().then((doc) => { note('focus', doc.activeElement.id || doc.activeElement.localName); });
      cy.window().then((win) => { note('events', win.log); });
      cy.get('#i').clear({ force: true });
      cy.get('#i').then(($i) => { note('cleared', $i.val()); });
    });
  }
});

describe('a page that asks for the focus', () => {
  const asked = {
    'a button that is disabled': '<button id="x" disabled>x</button>',
    'a button that is disabled and has a tabindex': '<button id="x" tabindex="-1" disabled>x</button>',
    'a field that is disabled and has a tabindex': '<input id="x" tabindex="0" disabled>',
    'a list that is disabled and has a tabindex': '<select id="x" tabindex="0" disabled><option>1</option></select>',
    'a button with a tabindex in a fieldset that is disabled': '<fieldset disabled><button id="x" tabindex="0">x</button></fieldset>',
    'a button in a fieldset that is disabled': '<fieldset disabled><button id="x">x</button></fieldset>',
    'a box that is hidden and has a tabindex': '<div id="x" tabindex="0" style="display: none">x</div>',
    'a box that cannot be seen and has a tabindex': '<div id="x" tabindex="0" style="visibility: hidden">x</div>',
    'a button that cannot be seen': '<button id="x" style="visibility: hidden">x</button>',
    'a box in what is inert': '<div inert><div id="x" tabindex="0">x</div></div>',
    'a box without a tabindex': '<div id="x">x</div>',
    'an editor': '<div id="x" contenteditable>x</div>',
    'a link without an address': '<a id="x">x</a>',
    'a link without an address, with a tabindex': '<a id="x" tabindex="wrong">x</a>',
  };
  for (const [name, element] of Object.entries(asked)) {
    it(`for ${name}`, () => {
      show(`<input id="i">${element}<script>
        log = [];
        for (const type of ['focus', 'focusin', 'blur', 'focusout', 'change']) window.addEventListener(type, (event) => {
          if (event.target !== window) log.push([type, event.target.id, event.isTrusted, document.activeElement.id].join(' '));
        }, true);
      </script>`);
      cy.window().then((win) => { win.x.focus(); note('from nothing', win.log.splice(0)); win.x.focus(); note('again', win.log.splice(0)); win.x.blur(); note('away', win.log.splice(0)); });
      cy.get('#i').type('ab');
      cy.window().then((win) => { win.log.splice(0); win.x.focus(); note('from a field', win.log.splice(0)); note('has it', win.document.activeElement.id); });
      cy.get('#x').click({ force: true });
      cy.window().then((win) => { note('pressed', win.log.splice(0)); });
      cy.focused().should((had) => { note('focused', had?.attr('id') ?? null); });
    });
  }
});

describe('a focus that a page takes its own way', () => {
  const page = (body, act = '') => `${body}<script>
    log = [];
    for (const type of ['mousedown', 'focus', 'focusin', 'blur', 'focusout', 'keydown', 'input', 'change', 'click']) window.addEventListener(type, (event) => {
      if (event.target !== window) log.push([type, event.target.id || event.target.localName, event.isTrusted, document.activeElement.id].join(' '));
    }, true);
    ${act}
  </script>`;
  const said = (name) => cy.window().then((win) => { note(name, [win.log.splice(0), win.document.activeElement.id]); });

  it('by the page itself', () => {
    show(page('<input id="i"><button id="b">b</button>'));
    cy.window().then((win) => { win.document.body.focus(); });
    said('from nothing');
    cy.get('#i').focus();
    cy.window().then((win) => { win.document.body.focus(); });
    said('from a field');
    cy.window().then((win) => { win.document.documentElement.focus(); });
    said('to the root');
  });

  it('while the focus moves', () => {
    show(page('<div id="d" tabindex="0">d</div><button id="b">b</button><button id="o">o</button>', 'd.addEventListener("focusout", () => b.focus());'));
    cy.get('#d').focus();
    said('begin');
    cy.get('#b').click();
    said('to what is pressed');
    cy.get('#d').focus();
    cy.get('#o').click();
    said('to something else');
    cy.window().then((win) => { win.d.focus(); win.log.splice(0); win.b.focus(); });
    said('by a script');
  });

  for (const type of ['pointerdown', 'mousedown', 'focusout', 'mouseup']) {
    it(`for what is pressed, on ${type}`, () => {
      show(page('<div id="d" tabindex="0">d</div><button id="b">b</button>', `window.addEventListener("${type}", () => b.focus());`));
      cy.get('#d').focus();
      cy.get('#b').click();
      said('press');
      cy.get('#b').click();
      said('press again');
    });
  }

  const typed = { 'a field': '<input id="x">', 'a box': '<div id="x" tabindex="0">x</div>', 'a button': '<button id="x">x</button>', 'an editor': '<div id="x" contenteditable>x</div>' };
  for (const [name, element] of Object.entries(typed)) for (const [from, start] of [['a button', '#b'], ['a field', '#i'], ['nothing', null]]) {
    it(`for ${name} whose press is prevented, from ${from}`, () => {
      show(page(`<button id="b">b</button><input id="i">${element}`, 'x.addEventListener("mousedown", (event) => event.preventDefault());'));
      if (start) cy.get(start).focus();
      cy.get('#x').type('a{downarrow}');
      said('type');
    });
  }
});

describe('Enter in a form', () => {
  const INSIDE = {
    button: '<button id="x" type="button">x</button>',
    reset: '<input id="x" type="reset">',
    image: '<input id="x" type="image" alt="x">',
    checkbox: '<input id="x" type="checkbox">',
    radio: '<input id="x" type="radio">',
    range: '<input id="x" type="range">',
    color: '<input id="x" type="color">',
    link: '<a id="x" href="#y">x</a>',
    select: '<select id="x"><option>1</option></select>',
    box: '<div id="x" tabindex="0">x</div>',
    text: '<textarea id="x"></textarea>',
    editor: '<div id="x" contenteditable>x</div>',
  };
  for (const [name, element] of Object.entries(INSIDE)) for (const [end, button] of [['with a button', '<button id="s">s</button>'], ['without one', '']]) {
    it(`${name} in a form ${end}`, () => {
      show(`<form id="f">${element}${button}</form><script>
        log = [];
        for (const type of ['click', 'submit', 'reset', 'toggle']) f.addEventListener(type, (event) => {
          log.push([type, event.target.id, event.bubbles, event.cancelable].join(' '));
          if (type === 'submit') event.preventDefault();
        }, true);
      </script>`);
      cy.get('#x').focus().type('{enter}');
      cy.window().then((win) => { note('enter', win.log); });
    });
  }
});

describe('scroll bars', () => {
  it('take room', () => {
    show('<div id="d" style="width: 100px; height: 100px; overflow: auto"><p style="height: 500px">x</p></div>');
    cy.window().then((win) => { note('of a box', win.d.offsetWidth - win.d.clientWidth); });
    show('<p style="height: 5000px">x</p>');
    cy.window().then((win) => { note('of the page', win.innerWidth - win.document.documentElement.clientWidth); });
  });

  const boxes = {
    plain: '',
    'of an odd size': 'width: 201px; height: 201px',
    'with a border': 'border: 10px solid',
    'with padding': 'padding: 20px',
    'with both': 'border: 10px solid; padding: 20px',
    'with both inside': 'border: 10px solid; padding: 20px; box-sizing: border-box',
    'without bars': 'border: 10px solid; padding: 20px; overflow: hidden',
  };
  for (const [name, style] of Object.entries(boxes)) {
    it(`move with a box ${name}`, () => {
      show(`<div id="d" style="width: 200px; height: 200px; overflow: auto; ${style}"><p style="width: 1000px; height: 1000px; margin: 0">x</p></div>`);
      for (const place of ['bottomRight', 'center', 'right', 'bottom']) {
        cy.get('#d').scrollTo(place, { ensureScrollable: false });
        cy.window().then((win) => { note(place, [win.d.scrollLeft, win.d.scrollTop]); });
      }
      cy.get('#d').scrollTo('50%', '25%', { ensureScrollable: false });
      cy.window().then((win) => { note('percent', [win.d.scrollLeft, win.d.scrollTop]); });
    });
  }

  it('move with the page', () => {
    show('<p style="width: 5000px; height: 5000px; margin: 0">x</p>');
    for (const place of ['bottomRight', 'center']) {
      cy.scrollTo(place);
      cy.window().then((win) => { note(place, [win.scrollX, win.scrollY]); });
    }
    cy.scrollTo('50%', '25%');
    cy.window().then((win) => { note('percent', [win.scrollX, win.scrollY]); });
  });
});

describe('contains inside', () => {
  const PAGES = {
    button: '<button id="x"><b id="i">one</b></button>',
    'button with more around it': '<button id="x"><i id="o"><b id="i">one</b></i> two</button>',
    link: '<a id="x" href="#"><b id="i">one</b></a>',
    label: '<label id="x"><b id="i">one</b></label>',
    'button in a list': '<ul id="x"><li id="l"><button id="b"><b id="i">one</b></button></li></ul>',
    'link in a button': '<button id="x"><a id="l" href="#"><b id="i">one</b></a></button>',
    'button with the words of its own': '<button id="x">one</button>',
    'part of a button': '<button id="b"><i id="x"><b id="i">one</b></i></button>',
    'box in a box': '<div id="x"><div id="o"><div id="i">one</div></div></div>',
  };
  for (const [name, body] of Object.entries(PAGES)) {
    it(`a ${name}`, () => {
      show(body);
      const id = (way) => ($found) => { note(way, $found.toArray().map((one) => one.id)); };
      cy.get('#x').contains('one').then(id('words'));
      cy.get('#x').contains(/^one$/).then(id('an expression'));
      cy.get('#x').contains('*', 'one').then(id('any element'));
      cy.get('#x').contains('#x', 'one').then(id('itself'));
      cy.get('#x').within(() => { cy.contains('one').then(id('within')); });
      cy.contains('one').then(id('the page'));
    });
  }

  const LISTS = {
    'the first has them itself': '<li id="a">one</li><li id="b"><b id="bb">one</b></li>',
    'the last has them itself': '<li id="a"><b id="ab">one</b></li><li id="b">one</li>',
    'both have a button': '<li id="a">one <button id="ab">two</button></li><li id="b"><button id="bb">one</button></li>',
    'one in the other': '<li id="a">one<ul><li id="b"><b id="bb">one</b></li></ul></li>',
  };
  for (const [name, body] of Object.entries(LISTS)) {
    it(`several: ${name}`, () => {
      show(`<ul>${body}</ul>`);
      const id = (way) => ($found) => { note(way, $found.toArray().map((one) => one.id)); };
      cy.get('li').contains('one').then(id('words'));
      cy.get('li').contains(/^one$/).then(id('an expression'));
      cy.get('li').contains('li', 'one').then(id('with a selector'));
    });
  }
});

describe('contains with a selector', () => {
  const PAGES = {
    'boxes in each other': ['div', '<div id="a"><div id="b"><div id="c">one</div></div></div>'],
    'boxes with words between': ['div', '<div id="a">one<div id="b">two <div id="c">one</div></div></div>'],
    'a word in a button': ['span', '<button id="a"><span id="b">one</span></button>'],
    'words in a word in a button': ['span, i', '<button id="a"><span id="b"><i id="c">one</i></span></button>'],
    'a link in a button': ['button, a', '<button id="a"><a id="b" href="#"><i id="c">one</i></a></button>'],
    'a button in a link': ['*', '<a id="a" href="#"><button id="b"><i id="c">one</i></button></a>'],
    'a box around a button': ['div, button', '<div id="a"><button id="b"><div id="c">one</div></button></div>'],
    'a class': ['.k', '<div id="a" class="k"><p id="b" class="k">one</p></div><p id="c" class="k">one</p>'],
  };
  for (const [name, [selector, body]] of Object.entries(PAGES)) {
    it(name, () => {
      show(`<section id="s">${body}</section>`);
      const id = (way) => ($found) => { note(way, $found.toArray().map((one) => one.id)); };
      cy.contains(selector, 'one').then(id('the page'));
      cy.get('#s').contains(selector, 'one').then(id('inside'));
      cy.get('#s').contains(selector, /^one$/).then(id('an expression'));
      cy.get('#a').contains(selector, 'one').then(id('inside the first'));
    });
  }
});

describe('a field that has the focus once it can be used', () => {
  const page = (later) => `<input id="x" disabled><input id="y"><script>
    log = [];
    for (const type of ['pointerover', 'mouseover', 'mousemove', 'pointerdown', 'mousedown', 'mouseup', 'click', 'focusin', 'focusout', 'keydown', 'input', 'change']) {
      document.addEventListener(type, (event) => { log.push(type + ' ' + event.target.id); }, true);
    }
    setTimeout(() => { x.disabled = false; ${later} }, 400);
  </script>`;
  const pages = { 'the page gives it': 'x.focus();', 'another has it': 'y.focus();', 'nothing has it': '' };
  const ways = {
    type: ($x) => $x.type('ab'),
    'type with force': ($x) => $x.type('ab', { force: true }),
    clear: ($x) => $x.clear(),
    click: ($x) => $x.click(),
  };
  for (const [name, later] of Object.entries(pages)) for (const [way, act] of Object.entries(ways)) {
    it(`${way}, and ${name}`, () => {
      show(page(later));
      act(cy.get('#x'));
      cy.window().then((win) => { note('says', win.log); note('value', win.x.value); });
    });
  }
});

describe('cy.focus on what is disabled', () => {
  const pages = {
    'a field': '<input id="x" disabled>',
    'a text area': '<textarea id="x" disabled></textarea>',
    'a list': '<select id="x" disabled><option>1</option></select>',
    'a button': '<button id="x" disabled>x</button>',
    'a field with a tabindex': '<input id="x" tabindex="0" disabled>',
    'a button with a tabindex': '<button id="x" tabindex="0" disabled>x</button>',
    'a field in a group': '<fieldset disabled><input id="x"></fieldset>',
    'a button in a group': '<fieldset disabled><button id="x">x</button></fieldset>',
    'a link': '<a id="x" href="#" disabled>x</a>',
    'a box': '<div id="x" tabindex="0" disabled>x</div>',
    'a field that is read-only': '<input id="x" readonly>',
    'a field that is hidden': '<input id="x" style="display: none">',
  };
  for (const [name, body] of Object.entries(pages)) {
    it(name, () => {
      show(`${body}<script>
        log = [];
        for (const type of ['focus', 'focusin', 'blur', 'focusout']) document.addEventListener(type, (event) => { log.push(type + ' ' + event.target.id); }, true);
        setTimeout(() => { for (const one of document.querySelectorAll('[disabled]')) one.disabled = false; x.removeAttribute('disabled'); x.style.display = ''; log.push('usable'); }, 600);
      </script>`);
      cy.on('fail', (error) => {
        note('fails', error.message.split('\n')[0]);
        note('says', cy.state('window').log);
        return false;
      });
      cy.get('#x').focus({ timeout: 1500 });
      cy.window().then((win) => { note('says', win.log); note('has it', win.document.activeElement.id); });
    });
  }
});

describe('typing where the focus is inside or around', () => {
  const pages = {
    'a box around the field': ['#x', '#f', '<div id="x"><input id="f"></div>'],
    'a box whose middle is not the field': ['#x', '#f', '<div id="x" style="height: 200px"><input id="f"></div>'],
    'a box whose middle is another field': ['#x', '#f', '<div id="x" style="width: 300px"><input id="f" style="width: 50px"><input id="g" style="width: 200px"></div>'],
    'a label around the field': ['#x', '#f', '<label id="x">l<input id="f"></label>'],
    'a label beside the field': ['#x', '#f', '<label id="x" for="f">label</label><input id="f">'],
    'a box around an editor': ['#x', '#f', '<div id="x"><div id="f" contenteditable>e</div></div>'],
    'a box around an editor with an element': ['#x', '#f', '<div id="x"><div id="f" contenteditable><p id="g">e</p></div></div>'],
    'an element of an editor': ['#x', '#f', '<div id="f" contenteditable><p id="x">e</p></div>'],
    'a box with a box in it that has the focus': ['#x', '#f', '<div id="x"><div id="f" tabindex="0">f</div></div>'],
    'a box that has the focus and an element in it': ['#x', '#x', '<div id="x" tabindex="0"><p id="g">g</p></div>'],
    'a button that has the focus and an element in it': ['#x', '#x', '<button id="x"><b id="g">g</b></button>'],
    'a box that has the focus and a field in it': ['#x', '#x', '<div id="x" tabindex="0"><input id="f"></div>'],
    'an element of a button that has the focus': ['#x', '#f', '<button id="f"><b id="x">x</b></button>'],
  };
  for (const [name, [subject, focused, body]] of Object.entries(pages)) for (const force of [false, true]) {
    it(`${name}${force ? ', by force' : ''}`, () => {
      show(`${body}<script>
        log = [];
        for (const type of ['pointerdown', 'mousedown', 'click', 'focusin', 'focusout', 'keydown', 'input']) {
          document.addEventListener(type, (event) => { log.push(type + ' ' + event.target.id); }, true);
        }
      </script>`);
      cy.on('fail', (error) => {
        note('fails', error.message.split('\n')[0]);
        note('says', cy.state('window').log);
        return false;
      });
      cy.window().then((win) => { win.document.querySelector(focused).focus(); win.log.length = 0; });
      cy.get(subject).type('a', { force });
      cy.window().then((win) => { note('says', win.log); note('has it', win.document.activeElement.id); });
    });
  }
});

describe('how soon the next command comes', () => {
  // The page needs 18 ms for what it does with an answer. Not every time counts: Cypress 16 is now and then quicker than that.
  const rounds = (go) => {
    let inTime = 0;
    cy.intercept('/api/users').as('users');
    show(`<button id="x">x</button><button id="y">y</button><script>
      x.onclick = () => {
        y.disabled = true;
        had = false;
        fetch('/api/users').then((one) => one.text()).then(() => { had = true; setTimeout(() => { y.disabled = false; }, 18); });
      };
    </script>`);
    for (let at = 0; at < 9; at++) {
      cy.get('#x').click();
      go(() => { inTime += 1; });
      cy.get('#y').should('be.enabled');
    }
    cy.then(() => { note('mostly in time', inTime > 4); });
  };

  it('after an answer', () => {
    rounds((good) => cy.wait('@users').then(() => { if (!cy.$$('#y')[0].disabled) good(); }));
  });
  it('cy.focus after an assertion', () => {
    rounds((good) => {
      cy.window().should((win) => expect(win.had).to.equal(true));
      cy.then(() => new Cypress.Promise((done) => done(cy.now('focus', cy.$$('#y')))).then(good, () => {}));
    });
  });
});
