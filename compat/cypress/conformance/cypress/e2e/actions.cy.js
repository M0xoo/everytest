const EVENTS = ['pointerover', 'pointerenter', 'mouseover', 'mouseenter', 'pointermove', 'mousemove', 'pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dblclick', 'auxclick', 'contextmenu', 'focus', 'focusin', 'blur', 'focusout', 'keydown', 'keypress', 'beforeinput', 'textInput', 'input', 'keyup', 'change', 'select', 'submit', 'pointerout', 'pointerleave', 'mouseout', 'mouseleave'];
/** Writes every event down, with what it says. */
const major = Number.parseInt(Cypress.version, 10);
const record = (body) =>
  show(`${body}<script>
    window.log = [];
    for (const type of ${JSON.stringify(EVENTS)}) window.addEventListener(type, (event) => {
      // Whether the window gets the focus again depends in Cypress on the test before.
      // Up to 15 it takes luck whether the browser tells of a selection before the next key.
      if (event.target === window || (type === 'select' && ${major < 16})) return;
      const more = event instanceof KeyboardEvent ? [event.key, event.code, event.which, event.location, event.ctrlKey, event.shiftKey, event.altKey, event.metaKey]
        : event instanceof InputEvent ? [event.inputType, event.data]
        : event instanceof MouseEvent ? [event.button, event.buttons, event.detail, Math.round(event.clientX), Math.round(event.clientY), event.pointerType ?? null] : [];
      window.log.push([type, event.target.id || event.target.nodeName, event.isTrusted, event.bubbles, event.cancelable, event.composed, ...more].join(' '));
      if (type === 'submit') event.preventDefault();
    }, true);
  </script>`);
const events = (name = 'events') => cy.window().then((win) => { note(name, win.log.splice(0)); });
const box = 'style="position:absolute;left:20px;top:20px;width:100px;height:40px"';

describe('the mouse', () => {
  it('clicks', () => {
    record(`<button id="b" ${box}>x</button><input id="i" ${box.replace('top:20px', 'top:120px')}>`);
    cy.get('#b').click();
    events();
    cy.get('#i').click();
    events('then an input');
    cy.get('#b').click();
    events('and back');
  });

  it('clicks where it is told', () => {
    record(`<div id="d" ${box}>x</div>`);
    for (const place of ['topLeft', 'top', 'topRight', 'left', 'center', 'right', 'bottomLeft', 'bottom', 'bottomRight']) cy.get('#d').click(place);
    cy.get('#d').click(15, 10);
    cy.window().then((win) => note('places', win.log.filter((line) => line.startsWith('click '))));
  });

  it('clicks with keys held', () => {
    show(`<button id="b">x</button><p id="p"></p><script>b.onclick = (e) => { p.textContent = [e.ctrlKey, e.shiftKey, e.altKey, e.metaKey] }</script>`);
    cy.get('#b').click({ ctrlKey: true, shiftKey: true });
    cy.get('#p').invoke('text').then((text) => note('keys', text));
    cy.get('#b').click({ altKey: true, metaKey: true });
    cy.get('#p').invoke('text').then((text) => note('keys', text));
  });

  it('clicks twice', () => {
    record(`<button id="b" ${box}>x</button>`);
    cy.get('#b').dblclick();
    events();
  });

  it('clicks right', () => {
    record(`<button id="b" ${box}>x</button>`);
    cy.get('#b').rightclick();
    events();
  });

  it('clicks many', () => {
    show('<button onclick="this.textContent = 1">0</button><button onclick="this.textContent = 1">0</button>');
    cy.get('button').click({ multiple: true });
    cy.get('button').then(($all) => note('texts', $all.text()));
  });

  it('refuses many', () => {
    failsWith('can only be called on a single element. Your subject contained 2 elements.');
    show('<button>0</button><button>0</button>');
    cy.get('button').click();
  });

  it('presses what a prevented mousedown leaves', () => {
    record(`<input id="i" ${box}><script>i.addEventListener('mousedown', (e) => e.preventDefault())</script>`);
    cy.get('#i').click();
    events();
  });

  it('presses labels, links and boxes', () => {
    show('<label id="l">Name <input id="i" type="checkbox"></label><a id="a" href="#there">go</a>');
    cy.get('#l').click();
    cy.get('#i').should('be.checked');
    cy.get('#a').click();
    cy.hash().should('eq', '#there');
  });

  it('waits until it can be pressed', () => {
    show(`<button id="b" disabled onclick="this.textContent = 'done'">x</button><script>setTimeout(() => { b.disabled = false }, 200)</script>`);
    cy.get('#b').click().should('have.text', 'done');
  });

  const refusals = {
    disabled: ['<button id="b" disabled>x</button>', 'disabled'],
    hidden: ['<button id="b" style="display:none">x</button>', 'not visible'],
    covered: ['<button id="b">x</button><div id="cover" style="position:fixed;inset:0">over</div>', 'covered'],
    'without pointer events': ['<button id="b" style="pointer-events:none">x</button>', 'pointer-events'],
    'in a disabled fieldset': ['<fieldset disabled><button id="b">x</button></fieldset>', ''],
  };
  for (const [name, [body, part]] of Object.entries(refusals)) {
    it(`refuses what is ${name}`, () => {
      failsWith(part);
      show(body);
      cy.get('#b').click({ timeout: 200 });
    });
    it(`is forced on what is ${name}`, () => {
      record(body);
      cy.get('#b').click({ force: true });
      cy.window().then((win) => note('clicks', win.log.filter((line) => /^(click|mousedown)/.test(line)).map((line) => line.split(' ').slice(0, 2))));
    });
  }

  it('waits until it stands still', () => {
    show(`<style>@keyframes move { from { left: 0 } to { left: 300px } } #b { position: absolute; animation: move .4s linear forwards }</style><button id="b">x</button>`);
    cy.get('#b').click();
  });

  const moving = (duration, more = '') => `<style>@keyframes move { from { left: 0 } to { left: 300px } } #b { position: absolute; animation: move ${duration} linear ${more} }</style><button id="b">x</button>`;
  const pressed = '<script>b.onclick = () => { window.left = getComputedStyle(b).left }</script>';
  it('waits for what moves slowly', () => {
    show(moving('4s', 'forwards') + pressed);
    cy.get('#b').click({ timeout: 6000 });
    cy.window().then((win) => note('slow', Number.parseFloat(win.left) < 50));
  });
  // Where it is when Cypress clicks differs from run to run: it looks at two moments that no frame has to be between.
  it('waits for what a script moves', () => {
    show(`<button id="b" style="position:absolute">x</button><script>let at = 0; const step = () => { b.style.left = (at += 20) + 'px'; if (at < 400) requestAnimationFrame(step); }; step()</script>${pressed}`);
    cy.get('#b').click();
    cy.window().its('left').should('be.a', 'string');
  });

  // Where frames are slow, as on a virtual Mac, Cypress clicks on it between two of them.
  (Cypress.platform === 'darwin' ? it.skip : it)('gives up on what a script never stops moving', () => {
    failsWith('currently animating');
    show('<style>#b { position: absolute }</style><button id="b">x</button><script>const { style } = document.styleSheets[0].cssRules[0]; let at = 0; const step = () => { style.left = (at = (at + 20) % 400) + "px"; requestAnimationFrame(step); }; step()</script>');
    cy.get('#b').click();
  });

  it('scrolls to it', () => {
    show('<div style="height:3000px">x</div><button id="b">x</button><div style="height:3000px">x</div>');
    cy.get('#b').click();
    cy.window().then((win) => note('top', Math.round(win.document.getElementById('b').getBoundingClientRect().top)));
    cy.get('#b').click({ scrollBehavior: 'center' });
    cy.window().then((win) => note('centre', Math.round(win.document.getElementById('b').getBoundingClientRect().top)));
  });

  it('scrolls past a fixed header', () => {
    show('<div style="position:fixed;top:0;left:0;right:0;height:60px;background:red" id="head">head</div><div style="height:2000px"></div><button id="b" onclick="this.textContent = 1">x</button><div style="height:2000px"></div>');
    cy.get('#b').click().should('have.text', '1');
  });

  it('is not trusted by the page', () => {
    show('<button id="b">x</button><script>b.onclick = (e) => { b.textContent = e.isTrusted }</script>');
    cy.get('#b').click().should('have.text', 'false');
  });
});

describe('the keyboard', () => {
  it('types', () => {
    record('<input id="i">');
    cy.get('#i').type('aB ').should('have.value', 'aB ');
    events();
  });

  it('types keys with names', () => {
    record('<form id="f"><input id="i" value="abc"></form>');
    cy.get('#i').type('{leftArrow}{backspace}x{del}{home}1{end}2');
    cy.get('#i').invoke('val').then((value) => note('value', value));
    events();
    cy.get('#i').type('{selectAll}new{esc}{enter}');
    events('and enter');
    cy.get('#i').invoke('val').then((value) => note('value', value));
  });

  it('holds keys', () => {
    record('<input id="i">');
    cy.get('#i').type('{ctrl}a{shift}b');
    events();
    cy.get('#i').type('{shift+alt+q}');
    events('together');
    cy.get('#i').type('{ctrl}', { release: false });
    cy.get('#i').type('z');
    events('kept');
  });

  it('types into every kind of field', () => {
    show(`<textarea id="t">x</textarea><div id="e" contenteditable>y</div><input id="n" type="number"><input id="d" type="date">
      <input id="m" type="month"><input id="w" type="week"><input id="c" type="time"><input id="l" type="datetime-local">
      <input id="em" type="email"><input id="p" type="password"><input id="x" maxlength="3"><input id="r" type="range"><input id="co" type="color">`);
    const typed = (id, text) => cy.get(id).type(text).then(($one) => note(id, $one.val() || $one.text()));
    typed('#t', 'a{enter}b');
    typed('#e', 'z{enter}w');
    typed('#n', '-1.5e2');
    typed('#d', '2026-01-02');
    typed('#m', '2026-01');
    typed('#w', '2026-W01');
    typed('#c', '10:30');
    typed('#l', '2026-01-02T10:30');
    typed('#em', 'a@b.c');
    typed('#p', 'secret');
    typed('#x', 'abcdef');
  });

  it('refuses a date that is none', () => {
    failsWith('yyyy-MM-dd');
    show('<input type="date">');
    cy.get('input').type('tomorrow');
  });

  it('refuses what cannot be typed into', () => {
    failsWith('not a typeable element');
    show('<p>x</p>');
    cy.get('p').type('x');
  });

  it('types into the field that a press on what is around it focuses', () => {
    show('<div id="around" style="width:200px"><input id="f" value="ab" style="width:190px"></div><script>heard = []; for (const name of ["focus", "input", "change", "blur"]) f.addEventListener(name, () => heard.push(name + f.value))</script>');
    cy.get('#around').type('cd');
    cy.get('#f').should('have.value', 'abcd').then(($f) => { note('focused', $f[0].ownerDocument.activeElement); }).blur();
    cy.window().then(({ heard }) => note('heard', [...heard]));
  });

  it('types into the field in a label', () => {
    show('<label id="around">Name <input id="f"></label>');
    cy.get('#around').type('abc');
    cy.get('#f').should('have.value', 'abc');
  });

  it('refuses what is around a field that the press misses', () => {
    failsWith('not a typeable element');
    show('<div id="around" style="height:300px"><input id="f"></div>');
    cy.get('#around').type('abc');
  });

  it('refuses a key nobody knows', () => {
    failsWith('not recognized');
    show('<input>');
    cy.get('input').type('{wrong}');
  });

  it('refuses nothing', () => {
    failsWith('empty string');
    show('<input>');
    cy.get('input').type('');
  });

  it('refuses a field that cannot be changed', () => {
    failsWith('readonly');
    show('<input readonly>');
    cy.get('input').type('x', { timeout: 200 });
  });

  it('takes braces as they are', () => {
    show('<input>');
    cy.get('input').type('{{}a}', {}).should('have.value', '{a}');
    cy.get('input').clear().type('{raw}', { parseSpecialCharSequences: false }).should('have.value', '{raw}');
  });

  it('types numbers and at the end', () => {
    show('<input value="1">');
    cy.get('input').type(23).should('have.value', '123');
  });

  it('types to the page', () => {
    record('<p>x</p>');
    cy.get('body').type('k');
    events();
  });

  it('sends a form with enter', () => {
    const forms = {
      'one field': '<form id="f"><input id="i"></form>',
      'two fields': '<form id="f"><input id="i"><input></form>',
      'two fields and a button': '<form id="f"><input id="i"><input><button id="go">go</button></form>',
      'a disabled button': '<form id="f"><input id="i"><input><button disabled>go</button></form>',
      'a plain button': '<form id="f"><input id="i"><input><button type="button">go</button></form>',
    };
    for (const [name, body] of Object.entries(forms)) {
      record(body);
      cy.get('#i').type('{enter}');
      cy.window().then((win) => note(name, win.log.filter((line) => /^(submit|click)/.test(line)).map((line) => line.split(' ').slice(0, 2).join(' '))));
    }
  });

  it('may be prevented', () => {
    show('<input id="i"><script>i.onkeydown = (e) => { if (e.key === "b") e.preventDefault() }; i.addEventListener("beforeinput", (e) => { if (e.data === "c") e.preventDefault() })</script>');
    cy.get('#i').type('abcd').should('have.value', 'ad');
  });

  it('says change when it leaves', () => {
    record('<input id="i"><input id="j">');
    cy.get('#i').type('x');
    cy.get('#j').click();
    cy.window().then((win) => note('events', win.log.filter((line) => /^(change|blur|focus)/.test(line)).map((line) => line.split(' ').slice(0, 2).join(' '))));
  });

  it('says change of a field that came while it typed', () => {
    record('<button id="b">b</button><input id="j"><script>b.onclick = () => { b.outerHTML = "<input id=i>"; i.focus(); }</script>');
    cy.get('#b').focus().type('{enter}ab');
    cy.get('#j').click();
    cy.get('#i').should('have.value', 'ab');
    cy.window().then((win) => note('events', win.log.filter((line) => /^(change|blur)/.test(line)).map((line) => line.split(' ').slice(0, 2).join(' '))));
  });

  it('clears', () => {
    record('<input id="i" value="abc"><textarea id="t">x</textarea>');
    cy.get('#i').clear().should('have.value', '');
    events();
    cy.get('#t').clear().should('have.value', '');
  });

  it('refuses to clear what has no text', () => {
    failsWith('clear');
    show('<p>x</p>');
    cy.get('p').clear();
  });

  it('works for a field that a framework controls', () => {
    show(`<input id="i"><script>
      let value = '';
      const own = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
      Object.defineProperty(i, 'value', { configurable: true, get() { return own.get.call(this) }, set(v) { value = String(v); own.set.call(this, v) } });
      i.addEventListener('input', () => { const now = own.get.call(i); document.title = now === value ? 'same' : 'changed ' + now; value = now; });
    </script>`);
    cy.get('#i').type('hey');
    cy.title().should('eq', 'changed hey');
  });
});

describe('choices', () => {
  it('ticks boxes', () => {
    record('<input id="a" type="checkbox" value="1"><input id="b" type="checkbox" value="2" checked><input id="r" type="radio" name="n" value="x"><input id="s" type="radio" name="n" value="y">');
    cy.get('#a').check().should('be.checked');
    events();
    cy.get('#a').check();
    events('already');
    cy.get('#b').uncheck().should('not.be.checked');
    cy.get('[type=radio]').check('y');
    cy.get('#s').should('be.checked');
    cy.get('[type=checkbox]').check(['1', '2']);
    cy.get(':checked').should('have.length', 3);
    cy.get('[type=checkbox]').uncheck('1').should('have.length', 2);
  });

  it('refuses to tick what is no box', () => {
    failsWith('check');
    show('<p>x</p>');
    cy.get('p').check();
  });

  it('refuses to untick a radio', () => {
    failsWith('uncheck');
    show('<input type="radio" checked>');
    cy.get('input').uncheck();
  });

  const menu = '<select id="s"><option value="1">One</option><option value="2">Two  words</option><option value="3" disabled>Three</option></select>';
  it('picks from a menu', () => {
    record(menu);
    cy.get('#s').select('Two words').should('have.value', '2');
    events();
    cy.get('#s').select('1').should('have.value', '1');
    cy.get('#s').select(1).should('have.value', '2');
    cy.get('#s').find('option:selected').should('have.text', 'Two  words');
  });
  it('picks several', () => {
    show('<select id="m" multiple><option value="1">One</option><option value="2">Two</option><option value="3">Three</option></select>');
    cy.get('#m').select(['1', 'Three']).invoke('val').should('deep.equal', ['1', '3']);
    cy.get('#m').select([]).invoke('val').should('deep.equal', []);
  });
  it('picks one from a list of one', () => {
    show(menu);
    cy.get('#s').select(['2']).should('have.value', '2');
  });
  it('picks from a list of none', () => {
    show(menu);
    cy.get('#s').select([]).invoke('val').should('be.null');
  });
  it('refuses a list of two where one can be picked', () => {
    failsWith('multiple');
    show(menu);
    cy.get('#s').select(['1', '2']);
  });
  it('refuses a choice that is not there', () => {
    failsWith('failed because it could not find');
    show(menu);
    cy.get('#s').select('Nine', { timeout: 200 });
  });
  it('refuses a choice that is disabled', () => {
    failsWith('disabled');
    show(menu);
    cy.get('#s').select('Three', { timeout: 200 });
  });
  it('refuses a menu that is none', () => {
    failsWith('select');
    show('<p>x</p>');
    cy.get('p').select('x');
  });
});

describe('other things done to elements', () => {
  it('triggers', () => {
    show(`<div id="d" style="position:absolute;left:10px;top:10px;width:100px;height:100px">x</div><script>
      window.log = [];
      for (const type of ['mouseover', 'mousedown', 'custom', 'keydown', 'input', 'touchstart']) d.addEventListener(type, (e) => {
        log.push([type, e.constructor.name, e.bubbles, e.cancelable, e.composed, e.clientX, e.clientY, e.button, e.which, e.key, e.keyCode, e.detail, e.extra].map(String).join(' '));
      });
      document.addEventListener('custom', () => log.push('bubbled'));
    </script>`);
    cy.get('#d').trigger('mouseover');
    cy.get('#d').trigger('mousedown', { button: 0, which: 1 });
    cy.get('#d').trigger('mousedown', 'topLeft', { extra: 'more' });
    cy.get('#d').trigger('mousedown', 5, 6);
    cy.get('#d').trigger('keydown', { keyCode: 27, key: 'Escape' });
    cy.get('#d').trigger('custom', { detail: 5 });
    cy.get('#d').trigger('custom', { bubbles: false });
    cy.get('#d').trigger('custom', { eventConstructor: 'CustomEvent', detail: { a: 1 } });
    cy.get('#d').trigger('input');
    cy.window().its('log').then((log) => note('events', log));
  });

  it('sends a form', () => {
    record('<form id="f"><input name="a"></form>');
    cy.get('#f').submit();
    events();
  });

  it('refuses to send what is no form', () => {
    failsWith('submit');
    show('<p>x</p>');
    cy.get('p').submit();
  });

  it('gives and takes the focus', () => {
    record('<input id="i"><p id="p">x</p>');
    cy.get('#i').focus();
    events();
    cy.get('#i').blur();
    events('blur');
  });

  it('refuses to take the focus from a number', () => {
    failsWith('failed because it requires');
    cy.wrap(5).blur();
  });

  it('refuses the focus for what cannot have it', () => {
    failsWith('focus');
    show('<p>x</p>');
    cy.get('p').focus();
  });

  it('refuses to blur what has no focus', () => {
    failsWith('blur');
    show('<input>');
    cy.get('input').blur();
  });

  it('scrolls', () => {
    show('<div id="d" style="width:100px;height:100px;overflow:auto"><div style="width:1000px;height:1000px"><p id="in" style="margin-top:600px">in</p></div></div><div style="height:3000px"></div><p id="end">end</p>');
    const at = (name) => cy.window().then((win) => note(name, [win.scrollX, win.scrollY, win.d.scrollLeft, win.d.scrollTop]));
    cy.scrollTo(0, 500);
    at('page');
    cy.scrollTo('bottom');
    cy.window().then((win) => note('bottom', Math.abs(win.scrollY + win.innerHeight - win.document.documentElement.scrollHeight) < 2));
    cy.scrollTo('top');
    cy.get('#d').scrollTo('right');
    at('right');
    cy.get('#d').scrollTo('50%', '25%');
    at('percent');
    cy.get('#d').scrollTo(10, 20, { duration: 100 });
    at('slowly');
    cy.get('#in').scrollIntoView().should('be.visible');
    cy.get('#end').scrollIntoView();
    cy.window().then((win) => note('end is near', win.scrollY > 1000));
  });

  it('refuses to scroll what does not', () => {
    failsWith('scroll');
    show('<p>x</p>');
    cy.get('p').scrollTo('bottom');
  });

  it('chooses files', () => {
    show(`<input id="f" type="file" multiple><div id="drop" style="width:100px;height:100px">drop</div><script>
      window.log = [];
      const read = async (kind, files) => { for (const file of files) log.push([kind, file.name, file.type, file.size, await file.text()].join('|')); log.push(kind + ' done'); };
      f.addEventListener('input', () => log.push('input'));
      f.addEventListener('change', () => read('change', f.files));
      for (const type of ['drag', 'dragenter', 'dragover']) drop.addEventListener(type, () => log.push(type));
      drop.addEventListener('drop', (e) => { e.preventDefault(); read('drop', e.dataTransfer.files) });
    </script>`);
    const said = (kind) => cy.window().its('log').should('include', `${kind} done`).then((log) => note(kind, log.splice(0)));
    cy.get('#f').selectFile('cypress/fixtures/words.txt');
    said('change');
    cy.get('#f').selectFile([{ contents: Cypress.Buffer.from('made'), fileName: 'made.txt' }, { contents: { a: 1 }, fileName: 'data.json', mimeType: 'text/x' }]);
    said('change');
    cy.get('#drop').selectFile('cypress/fixtures/table.csv', { action: 'drag-drop' });
    said('drop');
    cy.fixture('user.json', null).as('user');
    cy.get('#f').selectFile('@user');
    said('change');
  });

  it('refuses a file that is not there', () => {
    failsWith('selectFile');
    show('<input type="file">');
    cy.get('input').selectFile('cypress/fixtures/none.txt', { timeout: 200 });
  });
});

describe('what is in the way', () => {
  for (const position of ['sticky', 'fixed']) {
    it(`is scrolled past in a box, when it is ${position}`, () => {
      show(`<style>body { margin: 0 } #box { height: 300px; overflow: auto } #bar { position: ${position}; top: 0; height: 80px; width: 100%; background: #ccc } .far { height: 900px }</style>
        <div id="box"><div id="bar">bar</div><div class="far"></div><button id="b" onclick="this.textContent = 'pressed'">press</button><div class="far"></div></div>`);
      cy.get('#b').click().should('have.text', 'pressed');
      cy.get('#box').then(([box]) => note('scrolled', Math.round(box.scrollTop)));
    });
  }

  for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup']) {
    it(`opens at ${type}`, () => {
      record(`<button id="b" ${box}><span id="s">open</span></button><div id="over" ${box.replace('style="', 'style="display:none;z-index:1;')}>menu</div>
        <script>b.addEventListener('${type}', () => { over.style.display = 'block'; });</script>`);
      cy.get('#b').click();
      events();
    });
  }

  it('opens under a forced press', () => {
    record(`<button id="b" ${box}><span id="s">open</span></button><div id="over" ${box.replace('style="', 'style="display:none;z-index:1;')}>menu</div>
      <script>b.addEventListener('mousedown', () => { over.style.display = 'block'; });</script>`);
    cy.get('#b').click({ force: true });
    events();
  });

  for (const act of ['dblclick', 'rightclick']) {
    it(`opens under a ${act}`, () => {
      record(`<button id="b" ${box}>open</button><div id="over" ${box.replace('style="', 'style="display:none;z-index:1;')}>menu</div>
        <script>b.addEventListener('mousedown', () => { over.style.display = 'block'; });</script>`);
      cy.get('#b')[act]();
      events();
    });
  }

  it('is a child that goes away at the press', () => {
    record(`<button id="b" ${box}><span id="s">open</span></button><script>b.addEventListener('mousedown', () => { b.innerHTML = '<i id="n">new</i>'; });</script>`);
    cy.get('#b').click();
    events();
  });

  it('goes away when it is pressed', () => {
    record(`<button id="b" ${box}>open</button><div id="over" ${box}>menu</div><script>over.addEventListener('pointerdown', () => over.remove());</script>`);
    cy.get('#over').click();
    events();
  });

  it('is a field that is disabled, and the focus still moves', () => {
    record('<main tabindex="-1" id="m"><input id="i"><button id="off" disabled>off</button></main>');
    cy.get('#i').focus();
    cy.get('#off').click({ force: true });
    events();
    cy.focused().should('have.id', 'm');
  });
});
