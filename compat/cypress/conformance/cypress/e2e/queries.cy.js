describe('contains', () => {
  const which = (name) => ($found) => note(name, [$found.prop('tagName'), $found.attr('id') ?? null]);

  it('finds the deepest one', () => {
    show('<div id="a"><p id="b">Hello <b id="c">big</b> world</p></div>');
    cy.contains('Hello').then(which('Hello'));
    cy.contains('big').then(which('big'));
    cy.contains('Hello big world').then(which('across'));
    cy.contains('div', 'big').then(which('div'));
  });

  it('prefers what can be pressed', () => {
    show(`<form id="f"><span id="s0">Send</span></form>
      <button id="b"><i><span id="s1">Press</span></i></button>
      <a id="l" href="#"><span id="s2">Follow</span></a>
      <label id="la"><span id="s3">Name</span></label>
      <input id="i" type="submit" value="Submit me"><input id="t" type="text" value="Typed text">
      <input id="bt" type="button" value="Plain button">
      <button id="late">Order</button><p id="p">Order</p>`);
    for (const text of ['Send', 'Press', 'Follow', 'Name', 'Submit me', 'Plain button', 'Order']) cy.contains(text).then(which(text));
    cy.contains('p', 'Order').then(which('p Order'));
  });

  it('does not find what is typed', () => {
    failsWith('Expected to find content: \'Typed text\' but never did.');
    show('<input value="Typed text">');
    cy.contains('Typed text', { timeout: 100 });
  });

  it('is particular about case, and not about space', () => {
    show('<p id="a">Some   text\n   here</p><p id="b">x&nbsp;y</p><pre id="c">a   b</pre>');
    cy.contains('Some text here').then(which('space'));
    cy.contains('x y').then(which('nbsp'));
    cy.contains('some TEXT', { matchCase: false }).then(which('case'));
    cy.contains(/^some\s+text/i).then(which('regex'));
    cy.contains('some text').should('not.exist');
  });

  it('finds numbers and special characters', () => {
    show('<p id="a">42</p><p id="b">it\'s "so" \\ here</p><p id="c">$5.00 (+1)</p>');
    cy.contains(42).then(which('number'));
    cy.contains('it\'s "so"').then(which('quotes'));
    cy.contains('$5.00 (+1)').then(which('signs'));
  });

  it('looks inside the subject', () => {
    show('<ul><li id="a">x<b id="ab">one</b></li><li id="b"><b id="bb">one</b>y</li></ul>');
    cy.get('li').contains('one').then(which('first of them'));
    cy.get('#b').contains('one').then(which('inside'));
    cy.get('#b').contains('y').then(which('itself'));
    cy.get('ul').contains('li', 'y').then(which('li'));
    cy.contains('li', 'one').siblings().then(which('siblings'));
  });

  it('leaves scripts and styles out', () => {
    show('<script>var word = "hidden word"</script><style>.hiddenword{}</style><p id="p">hidden word</p>');
    cy.contains('hidden word').then(which('found'));
    cy.contains('hiddenword').should('not.exist');
  });

  it('refuses nothing', () => {
    failsWith('contains');
    cy.contains('');
  });

  it('says where it looked', () => {
    failsWith('within the selector');
    show('<p>x</p>');
    cy.contains('p', 'missing', { timeout: 100 });
  });
});

describe('finding elements', () => {
  const list = '<ul id="u"><li class="a">1</li><li class="b">2</li><li class="a c">3</li><li>4</li></ul><p id="p">after</p>';
  const texts = (name) => ($found) => note(name, $found.toArray().map((one) => one.textContent));

  it('goes through the family', () => {
    show(list);
    cy.get('#u').children().then(texts('children'));
    cy.get('#u').children('.a').then(texts('children .a'));
    cy.get('.b').next().then(texts('next'));
    cy.get('.b').prev().then(texts('prev'));
    cy.get('.b').nextAll().then(texts('nextAll'));
    cy.get('.c').prevAll().then(texts('prevAll'));
    cy.get('.b').nextUntil('li:last').then(texts('nextUntil'));
    cy.get('li:last').prevUntil('.a').then(texts('prevUntil'));
    cy.get('.b').siblings().then(texts('siblings'));
    cy.get('.b').siblings('.a').then(texts('siblings .a'));
    cy.get('.b').parent().then(($one) => note('parent', $one));
    cy.get('.b').parents().then(($all) => note('parents', $all.toArray().map((one) => one.localName)));
    cy.get('.b').parentsUntil('html').then(($all) => note('parentsUntil', $all.toArray().map((one) => one.localName)));
    cy.get('.b').closest('ul').then(($one) => note('closest', $one));
    cy.get('li').first().then(texts('first'));
    cy.get('li').last().then(texts('last'));
    cy.get('li').eq(1).then(texts('eq'));
    cy.get('li').eq(-1).then(texts('eq -1'));
    cy.get('li').filter('.a').then(texts('filter'));
    cy.get('li').filter((index) => index > 1).then(texts('filter by function'));
    cy.get('li').filter(':contains("2")').then(texts('filter contains'));
    cy.get('li').not('.a').then(texts('not'));
    cy.get('li').get('#p').then(texts('get starts over'));
  });

  it('knows the selectors of jQuery', () => {
    show(`${list}<input type="checkbox" checked><input type="text" value="t"><div style="display:none" id="h">h</div>`);
    cy.get('li:contains("3")').then(texts('contains'));
    cy.get('li:first').then(texts('first'));
    cy.get('li:eq(2)').then(texts('eq'));
    cy.get('li:odd').then(texts('odd'));
    cy.get(':checkbox').should('have.length', 1);
    cy.get('div:hidden').should('have.length', 1);
    cy.get('ul:has(.c)').should('have.length', 1);
    cy.get('li:not(.a):visible').then(texts('not visible'));
    cy.get('input[value="t"], .b').should('have.length', 2);
    cy.get('ul > li:nth-child(2)').then(texts('nth'));
  });

  it('gives up on a selector that is none', () => {
    failsWith('Syntax error');
    show('');
    cy.get('p[', { timeout: 100 });
  });

  it('gives up on a number', () => {
    failsWith('eq');
    show(list);
    cy.get('li').eq(9, { timeout: 100 });
  });

  it('gives up inside something', () => {
    failsWith('queried from');
    show(list);
    cy.get('#u').find('.none', { timeout: 100 });
  });

  it('stays within', () => {
    show('<div id="a"><p>in a</p></div><div id="b"><p>in b</p></div>');
    cy.get('#b').within(($b) => {
      note('subject', $b);
      cy.get('p').should('have.text', 'in b');
      cy.contains('in a').should('not.exist');
      cy.root().then(($root) => note('root', $root));
      cy.document().its('body').find('p').should('have.length', 2);
      cy.get('p', { withinSubject: null }).should('have.length', 2);
    }).then(($b) => note('after', $b));
    cy.get('p').should('have.length', 2);
    cy.root().then(($root) => note('root outside', $root));
  });

  it('refuses to be within two', () => {
    failsWith('within');
    show('<div>1</div><div>2</div>');
    cy.get('div').within(() => {});
  });

  it('is within itself', () => {
    show('<div id="a"><div id="b"><i>x</i></div><i>y</i></div>');
    cy.get('#a').within(() => {
      cy.get('#b').within(() => cy.get('i').should('have.length', 1));
      cy.get('i').should('have.length', 2);
    });
  });

  it('sees shadows', () => {
    show(`<div id="host"></div><script>
      host.attachShadow({ mode: 'open' }).innerHTML = '<button id="in">inside</button><p>text</p>';
      host.shadowRoot.querySelector('button').onclick = () => { document.title = 'pressed' };
    </script>`);
    cy.get('#in').should('not.exist');
    cy.get('#host').shadow().find('#in').should('have.text', 'inside').click();
    cy.title().should('eq', 'pressed');
    cy.get('#in', { includeShadowDom: true }).should('exist');
    cy.get('#host').find('p', { includeShadowDom: true }).should('have.text', 'text');
    cy.get('#host').shadow().contains('text').should('be.visible');
  });

  it('knows what has the focus', () => {
    show('<input id="a"><input id="b">');
    cy.focused().should('not.exist');
    cy.get('#a').focus();
    cy.focused().should('have.id', 'a');
    cy.get('#b').focus().should('have.focus').blur();
    cy.focused().should('not.exist');
  });

  it('knows the page', () => {
    cy.visit('/html?title=Named&body=x&q=1#part');
    cy.title().should('eq', 'Named');
    cy.url().should('include', '/html?title=Named').and('match', /#part$/);
    cy.hash().should('eq', '#part');
    cy.location('pathname').should('eq', '/html');
    cy.location('search').then((value) => note('search', value));
    cy.location().should((location) => {
      expect(location.hash).to.eq('#part');
      expect(location.origin).to.match(/^http:\/\/localhost/);
    });
    cy.location().then((location) => note('keys', Object.keys(location).sort()));
    cy.window().should('have.property', 'document');
    cy.document().its('contentType').should('eq', 'text/html');
    cy.window().then((win) => {
      note('window', [win === window, win.parent === window.parent, typeof win.parent.Cypress, typeof win.Cypress, win.top === win]);
      note('size', [win.innerWidth, win.innerHeight]);
    });
  });

  it('can be another size', () => {
    show('<p>x</p>');
    const size = (name) => cy.window().then((win) => note(name, [win.innerWidth, win.innerHeight]));
    cy.viewport(400, 300);
    size('numbers');
    cy.viewport('iphone-6');
    size('preset');
    cy.viewport('ipad-2', 'landscape');
    size('landscape');
    cy.then(() => note('config', [Cypress.config('viewportWidth'), Cypress.config('viewportHeight')]));
  });

  describe('a size for all tests', () => {
    beforeEach(() => { cy.viewport(320, 480); });
    it('lasts until the test is over', () => {
      show('<p>x</p>');
      cy.window().then((win) => note('size', [win.innerWidth, win.innerHeight]));
    });
  });

  it('is its first size again', () => {
    show('');
    cy.window().then((win) => note('size', [win.innerWidth, win.innerHeight]));
  });

  it('refuses a size nobody knows', () => {
    failsWith('viewport');
    cy.viewport('fridge');
  });
});

describe('what is seen', () => {
  const cases = {
    plain: '<p id="x">x</p>',
    'display none': '<p id="x" style="display:none">x</p>',
    'visibility hidden': '<p id="x" style="visibility:hidden">x</p>',
    transparent: '<p id="x" style="opacity:0">x</p>',
    'transparent parent': '<div style="opacity:0"><p id="x">x</p></div>',
    'no size': '<p id="x" style="width:0;height:0"></p>',
    'no size, overflow hidden': '<p id="x" style="width:0;height:0;overflow:hidden">x</p>',
    empty: '<span id="x"></span>',
    'cut off': '<div style="width:50px;height:50px;overflow:hidden;position:relative"><p id="x" style="position:absolute;left:100px">x</p></div>',
    'scrolled away': '<div style="width:50px;height:50px;overflow:auto"><div style="height:500px"></div><p id="x">x</p></div>',
    covered: '<p id="x" style="position:fixed;top:0;left:0">x</p><div style="position:fixed;inset:0;background:red"></div>',
    'far below': '<div style="height:3000px"></div><p id="x">x</p>',
    'off the page': '<p id="x" style="position:absolute;left:-9999px">x</p>',
    'scaled away': '<p id="x" style="transform:scale(0)">x</p>',
    'turned away': '<p id="x" style="backface-visibility:hidden;transform:rotateY(180deg)">x</p>',
    'closed details': '<details><summary>s</summary><p id="x">x</p></details>',
    option: '<select><option id="x">x</option></select>',
    'hidden select option': '<select style="display:none"><option id="x">x</option></select>',
    'input type hidden': '<input id="x" type="hidden">',
    'visible child of hidden': '<div style="visibility:hidden"><p id="x" style="visibility:visible">x</p></div>',
    'height by child': '<div id="x" style="height:0"><p style="position:absolute">x</p></div>',
    'br': '<br id="x">',
    'body': '',
  };
  for (const [name, body] of Object.entries(cases)) {
    it(`${name}`, () => {
      show(body);
      cy.get(name === 'body' ? 'body' : '#x').then(($x) => {
        note('seen', [Cypress.dom.isVisible($x[0]), $x.is(':visible'), $x.is(':hidden')]);
      });
    });
  }
});
