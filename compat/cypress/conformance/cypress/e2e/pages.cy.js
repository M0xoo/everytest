const other = `http://127.0.0.1:${Cypress.config('baseUrl').split(':')[2]}`;

describe('visiting', () => {
  it('waits for the page', () => {
    show('<script>window.loaded = []; addEventListener("load", () => loaded.push("load"))</script>');
    cy.window().its('loaded').should('deep.equal', ['load']);
    cy.visit('/html?body=x').then((win) => note('gives', [win.document.title, win === win.window]));
  });
  it('tells before and after', () => {
    const order = [];
    cy.on('window:before:load', (win) => order.push(['before:load', win.document.readyState, win.location.pathname]));
    cy.on('window:load', (win) => order.push(['load', win.document.readyState]));
    cy.on('url:changed', (url) => order.push(['url', url.replace(/^.*\/html/, '/html')]));
    cy.on('window:before:unload', () => order.push(['before:unload']));
    cy.on('window:unload', () => order.push(['unload']));
    cy.visit('/html?body=x', {
      onBeforeLoad: (win) => { order.push('onBeforeLoad'); win.early = 'yes'; },
      onLoad: (win) => order.push(['onLoad', win.early]),
    });
    cy.visit('/html?body=y');
    cy.then(() => note('order', order));
  });
  it('takes options', () => {
    const echo = (name) => cy.get('#echo').invoke('text').then((text) => note(name, JSON.parse(text)));
    cy.visit('/echo-page', { qs: { a: '1', b: 'x y' } });
    echo('qs');
    cy.visit({ url: '/echo-page', method: 'POST', body: { a: 1 }, headers: { 'X-Given': 'h' } });
    echo('post');
    cy.visit('/echo-page', { auth: { username: 'u', password: 'p' } });
    echo('auth');
  });
  it('fails on a bad status', () => {
    failsWith('404');
    cy.visit('/page-status/404');
  });
  it('may have a bad status', () => {
    cy.visit('/page-status/500', { failOnStatusCode: false });
    cy.contains('status');
  });
  it('fails on what is no page', () => {
    failsWith('content-type');
    cy.visit('/api/users');
  });
  it('fails without a server', () => {
    failsWith('cy.visit() failed trying to load');
    cy.visit('http://localhost:1/', { retryOnNetworkFailure: false });
  });
  it('needs an address', () => {
    failsWith('visit');
    cy.visit();
  });
  it('only moves for a hash', () => {
    show('<p id="p">x</p>');
    cy.window().then((win) => { win.same = true; });
    cy.location('href').then((href) => cy.visit(`${href}#there`));
    cy.window().then((win) => note('same page', win.same === true));
    cy.hash().should('eq', '#there');
  });
  it('follows', () => {
    cy.visit(`/redirect?to=${encodeURIComponent('/html?title=There')}`);
    cy.title().should('eq', 'There');
  });
  it('waits for a page that a click opens', () => {
    show('<a href="/html?title=Next&body=next">go</a>');
    cy.contains('go').click();
    cy.contains('next');
    cy.title().should('eq', 'Next');
    cy.go('back');
    cy.contains('go');
    cy.go(1);
    cy.contains('next');
    cy.reload().then((win) => note('reload gives', Boolean(win.document)));
    cy.contains('next');
  });
  it('waits for a slow script', () => {
    show('<p>x</p><script src="/api/slow?ms=300" type="text/plain"></script><img src="/api/slow?ms=300">');
    cy.window().then((win) => note('ready', win.document.readyState));
  });
  it('waits when a form leads on', () => {
    show('<form action="/echo-page" method="post"><input name="a" value="1"><button>Send</button></form>');
    cy.contains('Send').click();
    cy.get('#echo').invoke('text').then((text) => note('sent', JSON.parse(text)));
  });
  it('refuses to go nowhere', () => {
    failsWith('go');
    cy.go('sideways');
  });
  it('loads a page that does not want a frame', () => {
    cy.visit('/strict');
    cy.get('#strict').should('exist');
    cy.title().should('eq', 'ran');
  });
  it('is asked and told', () => {
    show('<button id="c">c</button><button id="a">a</button><p id="p"></p><script>c.onclick = () => { p.textContent = confirm("Sure?") }; a.onclick = () => { alert("Look"); p.textContent = "told" }</script>');
    const said = [];
    cy.on('window:confirm', (text) => void said.push(text));
    cy.on('window:alert', (text) => void said.push(text));
    cy.get('#c').click();
    cy.get('#p').should('have.text', 'true');
    cy.get('#a').click();
    cy.get('#p').should('have.text', 'told');
    cy.then(() => cy.on('window:confirm', () => false));
    cy.get('#c').click();
    cy.get('#p').should('have.text', 'false').then(() => note('said', said));
  });
  it('answers a prompt that is stubbed', () => {
    show('<button onclick="document.title = prompt(\'Name?\')">p</button>', { onBeforeLoad: (win) => cy.stub(win, 'prompt').returns('Ada') });
    cy.get('button').click();
    cy.title().should('eq', 'Ada');
  });
  it('keeps window.open away', () => {
    show('<button onclick="window.open(\'/html\', \'_blank\')">o</button>');
    cy.window().then((win) => cy.stub(win, 'open').as('open'));
    cy.get('button').click();
    cy.get('@open').should('have.been.calledOnceWith', '/html', '_blank');
  });
  it('goes to another origin', () => {
    cy.visit(`${other}/html?title=Other&body=there`);
    cy.contains('there');
    cy.location('origin').then((origin) => note('origin', origin.replace(/:\d+$/, '')));
  });
  it('fails: two origins in one test without cy.origin', () => {
    show('<p>one</p>');
    cy.visit(`${other}/html?body=two`);
    cy.get('body', { timeout: 500 }).contains('two', { timeout: 500 });
  });
  it('uses another origin', () => {
    show('<p>one</p>');
    cy.origin(other, { args: { word: 'given' } }, ({ word }) => {
      cy.visit('/html?body=two');
      cy.contains('two').invoke('text').then((text) => `${text} ${word}`);
    }).then((value) => note('gives', value));
    show('<p>back</p>');
    cy.contains('back');
  });
  it('waits when it is asked to', () => {
    show('<p>x</p><script>setTimeout(() => { document.body.innerHTML = "<p id=late>late</p>" }, 200)</script>');
    cy.get('#late');
  });
  it('sees inside a frame', () => {
    show('<iframe id="f" src="/html?body=%3Cb%3Einside%3C/b%3E"></iframe>');
    cy.get('#f').its('0.contentDocument.body').should('not.be.empty').then(cy.wrap).find('b').should('have.text', 'inside');
  });
});

const turns = [];
describe('hooks around another origin', () => {
  before(() => { turns.push('before'); });
  beforeEach(() => { turns.push('beforeEach'); });
  it('visits one', () => {
    cy.visit(`${other}/html?body=one`);
    cy.contains('one').then(() => turns.push('one'));
  });
  it('visits the other', () => {
    show('<p>two</p>');
    cy.contains('two').then(() => turns.push('two'));
  });
  it('says what was run', () => note('turns', turns));
});

describe('time', () => {
  it('stands still', () => {
    cy.clock();
    show('<p id="p">0</p><script>let n = 0; setInterval(() => { p.textContent = ++n }, 1000)</script>');
    cy.window().then((win) => note('now', win.Date.now()));
    cy.tick(3000).then((clock) => note('tick gives', typeof clock.tick));
    cy.get('#p').should('have.text', '3');
    cy.window().then((win) => note('later', [win.Date.now(), new win.Date().getTime()]));
    cy.clock().then((clock) => clock.restore());
    cy.window().then((win) => note('back', win.Date.now() > 1e12));
  });
  it('starts when it is told', () => {
    cy.clock(new Date(2026, 0, 2, 3, 4, 5));
    show('<p id="p"></p><script>p.textContent = new Date().getFullYear() + " " + new Date().getMinutes()</script>');
    cy.get('#p').should('have.text', '2026 4');
  });
  it('stops only what is named', () => {
    cy.clock(0, ['Date']);
    show('<p id="p">x</p><script>setTimeout(() => { p.textContent = Date.now() }, 50)</script>');
    cy.get('#p').should('have.text', '0');
  });
  for (const [name, given] of Object.entries({ all: [], 'the date': [0, ['Date']], 'the timers': [0, ['setTimeout', 'clearTimeout']] })) {
    it(`leaves the rest as it was, with ${name} stopped`, () => {
      const TIMED = ['setImmediate', 'cancelAnimationFrame', 'requestIdleCallback', 'cancelIdleCallback', 'queueMicrotask'];
      const isNative = (value) => (value === undefined ? 'missing' : /\[native code\]/.test(Function.prototype.toString.call(value)));
      cy.clock(...given);
      show('<p>one</p>');
      cy.window().then((win) => {
        note('its own', TIMED.map((one) => [one, isNative(win[one])]));
        const { performance } = win;
        note('performance', [Object.prototype.toString.call(performance), performance instanceof win.Performance, isNative(performance.now), typeof performance.timeOrigin, typeof performance.timing]);
        note('its functions', ['getEntries', 'getEntriesByType', 'mark', 'measure', 'toJSON'].map((one) => [one, isNative(performance[one])]));
        note('entries', Array.isArray(performance.getEntriesByType?.('navigation')) && performance.getEntriesByType('navigation').length);
        win.before = [performance.now(), win.Date.now()];
      });
      cy.tick(5000);
      cy.window().then((win) => { note('went on by 5 seconds', [win.performance.now() - win.before[0] >= 5000, win.Date.now() - win.before[1] >= 5000]); });
    });
  }
  it('says when the page began', () => {
    const about = ({ performance, Date }) => [typeof performance.timeOrigin === 'number' && performance.timeOrigin, performance.now(), Date.now()];
    cy.clock(5000);
    show('<p>one</p>');
    cy.window().then((win) => { note('first page', about(win)); });
    cy.tick(700);
    cy.window().then((win) => { note('later', about(win)); });
    show('<p>two</p>');
    cy.window().then((win) => { note('second page', about(win)); });
    cy.tick(40);
    cy.window().then((win) => { note('later there', about(win)); });
    cy.clock().then((clock) => { note('the clock says', clock.details().now); });
  });
  it('moves on again in the next test', () => {
    show('<p id="p">x</p><script>setTimeout(() => { p.textContent = "ran" }, 50)</script>');
    cy.get('#p').should('have.text', 'ran');
  });
  it('needs a clock to tick', () => {
    failsWith('clock');
    cy.tick(10);
  });
});

describe('stubs and spies', () => {
  it('replace and watch', () => {
    const thing = { say: (word) => `said ${word}`, add: (a, b) => a + b };
    cy.spy(thing, 'add').as('add');
    cy.stub(thing, 'say').returns('stubbed').as('say');
    note('results', [thing.add(1, 2), thing.say('x')]);
    cy.get('@add').should('have.been.calledOnce').and('have.been.calledWith', 1, 2);
    cy.get('@say').should('be.called').its('firstCall.args').should('deep.equal', ['x']);
    expect(thing.say).to.be.calledWith('x');
    expect(thing.say).not.to.be.calledWith('y');
    expect(thing.say).to.have.callCount(1);
    expect(thing.add).to.have.returned(3);
    const free = cy.stub().callsFake((a) => a * 2);
    note('fake', [free(4), free.callCount]);
    const by = cy.stub();
    by.withArgs('a').returns(1);
    by.withArgs('b').resolves(2);
    by.onCall(2).throws(new Error('third'));
    note('with args', by('a'));
    expect(thing.say).to.be.calledWithMatch(Cypress.sinon.match.string);
    cy.wrap(thing).invoke('say').should('eq', 'stubbed');
  });
  const shared = { real: () => 'real' };
  it('are gone after a test', () => {
    cy.stub(shared, 'real').returns('not');
    expect(shared.real()).to.eq('not');
  });
  it('were gone', () => expect(shared.real()).to.eq('real'));
  it('wait for a call', () => {
    const watch = cy.stub().as('watch');
    setTimeout(() => watch('late'), 150);
    cy.get('@watch').should('have.been.calledWith', 'late');
  });
  it('say what was called', () => {
    failsWith('expected');
    const watch = cy.stub().as('watch');
    watch('one', { a: 1 });
    cy.get('@watch', { timeout: 100 }).should('have.been.calledWith', 'two');
  });
  it('watch the page', () => {
    show('<button onclick="console.log(\'pressed\', 1)">x</button>', { onBeforeLoad: (win) => cy.spy(win.console, 'log').as('log') });
    cy.get('button').click();
    cy.get('@log').should('be.calledWith', 'pressed', 1);
  });
});
