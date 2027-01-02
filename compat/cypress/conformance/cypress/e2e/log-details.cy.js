// What plugins read in an entry of the log: what the page does by itself, and what stands beside the name.

const OWN = ['command', 'text', 'displayName', 'type', 'event', 'instrument', 'state', 'alias', 'aliasType', 'referencesAlias', 'group', 'groupLevel', 'groupStart', 'url', 'status', 'method', 'numResponses', 'response', 'isStubbed', 'sessionInfo', 'timeout', 'err'];
const told = (value, depth = 0) => {
  if (typeof value === 'function') return 'a function';
  if (typeof value === 'string') return value.split('\n    at ')[0].replace(/\d+(\.\d+)?( ?ms\b)/g, 'N$2').slice(0, 300);
  if (value === null || typeof value !== 'object') return value;
  if (value.window === value) return 'a window';
  if (value.nodeType) return `<${value.localName ?? 'document'}>`;
  if (value.jquery) return value.toArray().map((one) => told(one));
  if (value instanceof Error || value.stack) return `${value.name}: ${value.message}`;
  if (depth > 5) return 'more';
  if (Array.isArray(value)) return value.slice(0, 5).map((one) => told(one, depth + 1));
  const one = (key) => {
    // Which headers there are is compared in the other files.
    if (/headers$/i.test(key) && value[key]) return Object.entries(value[key]).filter(([name]) => /^(content-type|x-.*)$/i.test(name)).map((header) => header.join(': '));
    return /duration|takenAt|dimensions|^size$|Call #|stack|^(id|routeId|expiry)$|browserRequestId/i.test(key) ? typeof value[key] : told(value[key], depth + 1);
  };
  return Object.fromEntries(Object.keys(value).sort().filter((key) => key !== 'snapshot').map((key) => [key, one(key)]));
};
/** The events that a press and words bring, which Cypress shows as tables. */
const tablesOf = ({ table }) => Object.fromEntries(Object.entries(table ?? {}).map(([name, read]) => [name, told(read())]));
const shape = ({ name: command, message: text, ...given }, ids) => {
  const all = { command, text, ...given };
  if (all.group) all.group = ids.get(all.group) ?? 'unknown';
  return Object.fromEntries(OWN.filter((name) => all[name] !== undefined && all[name] !== null).map((name) => [name, told(all[name])]));
};
/** Every entry as it began, the states it went through, and as it was in the end. */
const listen = (on = cy) => {
  const ids = new Map();
  const entries = new Map();
  on.on('log:added', (given) => {
    ids.set(given.id, `${given.name}-${ids.size}`);
    const began = shape(given, ids);
    entries.set(given.id, { began, states: [given.state], ended: began, shown: told(given.renderProps), details: told(given.consoleProps) });
  });
  on.on('log:changed', (given) => {
    const entry = entries.get(given.id);
    if (!entry) return;
    if (entry.states.at(-1) !== given.state) entry.states.push(given.state);
    Object.assign(entry, { ended: shape(given, ids), shown: told(given.renderProps), details: told(given.consoleProps) });
  });
  return () => [...entries.values()].map(({ began: { text, type, displayName, url }, states: _, ...more }) => ({ began: { text, type, displayName, url }, ...more }));
};
const PAGE = '<a id="to" href="/html?body=there">there</a><a id="part" href="#part">part</a><form id="f" action="/html"><input name="n" value="1"><button id="send">Send</button></form><p class="p">1</p><p class="p">2</p>';

describe('the details of the log', () => {
  const says = (title, run, after = 100) => it(title, () => {
    show(PAGE);
    cy.then(() => {
      const heard = listen();
      run();
      cy.wait(after, { log: false }).then(() => heard().forEach((entry, index) => note(`entry ${index}`, entry)));
    });
  });

  says('a link', () => { cy.get('#to').click(); cy.contains('p', 'there').should('not.exist'); });
  says('a link in the page', () => { cy.get('#part').click(); });
  says('a button that sends a form', () => { cy.get('#send').click(); });
  says('a form that is stopped', () => {
    cy.window({ log: false }).then((win) => win.document.querySelector('#f').addEventListener('submit', (event) => event.preventDefault()));
    cy.get('#send').click();
  });
  says('a page that moves itself', () => {
    cy.window({ log: false }).then((win) => { win.history.pushState({}, '', '/pushed'); win.history.replaceState({}, '', '/replaced'); win.location.hash = 'x'; });
    cy.wait(50, { log: false });
    cy.window({ log: false }).then((win) => { win.location.href = '/redirect?to=/html'; });
    cy.wait(200, { log: false });
    cy.window({ log: false }).then((win) => win.location.reload());
    cy.wait(200, { log: false });
  });
  says('a page that is led on', () => {
    cy.window({ log: false }).then((win) => { win.location.href = '/redirect?to=/html'; });
    cy.wait(200, { log: false });
    cy.window({ log: false }).then((win) => { win.history.pushState({}, '', '/pushed'); win.location.href = '/html?body=next'; });
    cy.wait(200, { log: false });
    cy.window({ log: false }).then((win) => win.location.reload());
    cy.wait(200, { log: false });
  });
  says('a page that goes back', () => {
    cy.window({ log: false }).then((win) => { win.history.pushState({}, '', '/pushed'); });
    cy.wait(50, { log: false });
    cy.window({ log: false }).then((win) => win.history.back());
    cy.wait(100, { log: false });
  });
  says('a visit, a reload and a step back', () => {
    cy.visit('/html?body=one');
    cy.visit('/redirect?to=/html');
    cy.reload();
    cy.go('back');
    cy.visit('/html?body=one#a');
    cy.visit('/html?body=one#b');
  });

  const asks = (title, ask, before = () => {}) => says(title, () => {
    before();
    cy.window({ log: false }).then({ log: false }, (win) => ask(win));
    cy.wait(150, { log: false });
  });
  const sent = (win, method, url, body) => new Cypress.Promise((resolve) => {
    const request = new win.XMLHttpRequest();
    request.open(method, url);
    request.setRequestHeader('content-type', 'application/json');
    request.onloadend = () => resolve(null);
    request.send(body);
  });
  asks('a fetch', (win) => win.fetch('/api/users').then(() => null));
  asks('an XHR', (win) => sent(win, 'POST', '/api/echo', '{"a":1}'));
  asks('requests that go wrong', (win) => win.fetch('/api/status/404').then(() => sent(win, 'GET', '/api/status/500')).then(() => win.fetch('/nowhere-at-all')).then(() => null));
  it('hears of every answer', () => {
    show(PAGE);
    cy.then(() => {
      const heard = listen();
      cy.window({ log: false }).then({ log: false, timeout: 10_000 }, async (win) => { for (let count = 0; count < 100; count++) await sent(win, 'GET', '/api/status/500'); });
      cy.wait(150, { log: false }).then(() => note('answers', heard().map(({ ended }) => ended?.state)));
    });
  });
  asks('a request that is led on', (win) => win.fetch('/redirect?to=/api/users').then(() => null));
  asks('a request that is given up', (win) => {
    const control = new win.AbortController();
    const asked = win.fetch('/api/slow?ms=2000', { signal: control.signal }).then(() => null, () => null);
    setTimeout(() => control.abort(), 50);
    return asked;
  });
  asks('a request nobody can answer', (win) => win.fetch('http://localhost:4599/x').then(() => null, () => null));
  asks('no requests of the program', (win) => new Cypress.Promise((resolve) => {
    const image = new win.Image();
    image.onerror = () => resolve(null);
    image.src = '/nowhere.png';
    win.navigator.sendBeacon('/api/echo', 'x');
  }));
  asks('a request to elsewhere', (win) => win.fetch('http://127.0.0.1:4601/api/open').then(() => null, () => null));
  asks('a request that waits', (win) => void win.fetch('/api/slow?ms=3000'));
  const both = (win) => win.fetch('/api/users?a=1').then(() => sent(win, 'POST', '/api/echo', 'x')).then(() => null);
  asks('a route', both, () => { cy.intercept('/api/users*').as('users'); cy.intercept('POST', '/api/echo'); });
  asks('a route that answers', both, () => { cy.intercept('/api/users*', { body: [] }).as('users'); cy.intercept('POST', '/api/echo', { statusCode: 404, body: 'none' }); });
  asks('a route that answers by a function', both, () => { cy.intercept('/api/users*', (req) => req.reply({ a: 1 })).as('users'); cy.intercept('POST', '/api/echo', (req) => { req.alias = 'given'; req.continue((res) => { res.body = 'other'; }); }); });
  asks('two routes', both, () => { cy.intercept('/api/**').as('all'); cy.intercept('GET', '/api/users*', (req) => { req.headers['x-given'] = '1'; }).as('users'); });
  asks('a route that breaks', (win) => win.fetch('/api/users').then(() => null, () => null), () => { cy.intercept('/api/users', { forceNetworkError: true }).as('broken'); });
  asks('a route without the log', both, () => { cy.intercept('/api/users*', { log: false }); cy.intercept({ method: 'POST', url: '/api/echo' }, { log: false, body: 'x' }); });
  says('a wait for a route', () => {
    cy.intercept('/api/users').as('users');
    cy.window({ log: false }).then((win) => { win.fetch('/api/users'); win.fetch('/api/users'); });
    cy.wait(['@users', '@users']);
    cy.window({ log: false }).then((win) => win.fetch('/api/users').then(() => null));
    cy.wait('@users');
    cy.get('@users').its('response.statusCode');
  });
  says('a wait for an answer of the test', () => {
    cy.intercept('/api/users', { body: [1] }).as('users');
    cy.window({ log: false }).then((win) => win.fetch('/api/users').then(() => null));
    cy.wait('@users').its('response.body');
    cy.get('@users.all').its('length');
  });
  says('a request of the test', () => { cy.request('/api/users').then((response) => note('has a body', 'requestBody' in response)); cy.request({ method: 'POST', url: '/api/echo', body: { a: 1 } }).its('requestBody'); cy.request({ url: '/api/status/404', failOnStatusCode: false }); });

  const session = (options) => cy.session('details', () => { cy.visit('/html'); cy.setCookie('s', '1'); cy.window({ log: false }).then((win) => win.localStorage.setItem('l', '1')); }, options);
  says('a session that is made', () => { session(); });
  says('a session that is there', () => { session(); });
  says('a session that is looked at', () => { cy.session('looked', () => { cy.setCookie('s', '1'); }, { validate: () => { cy.getCookie('s').should('exist'); } }); });
  says('a session that is looked at again', () => { cy.session('looked', () => { cy.setCookie('s', '1'); }, { validate: () => { cy.getCookie('s').should('exist'); } }); });
  says('a session that is no good', () => {
    let times = 0;
    const options = { validate: () => { times++; if (times === 2) return Promise.resolve(false); return undefined; } };
    cy.session('worn', () => { cy.setCookie('s', '1'); }, options);
    cy.session('worn', () => { cy.setCookie('s', '1'); }, options);
  });
  describe('without isolation', { testIsolation: false }, () => {
    says('a session', () => { cy.session('kept', () => { cy.setCookie('s', '1'); }); });
  });

  says('tables of events', () => {
    cy.then(() => {
      const logs = [];
      cy.on('log:changed', (given) => { if (given.ended && ['click', 'type', 'clear'].includes(given.name)) logs.push([given.name, given.consoleProps]); });
      cy.get('#part').click();
      cy.get('input').clear();
      cy.get('input').type('aB{enter}');
      cy.wait(200, { log: false }).then(() => logs.forEach(([command, props], index) => note(`${command} ${index}`, tablesOf(props))));
    });
  });
  says('commands', () => {
    cy.get('.p');
    cy.get('.none').should('not.exist');
    cy.get('#f').within(() => { cy.get('input').type('ab', { delay: 0 }); });
    cy.get('.p').first().invoke('text').should('eq', '1');
    cy.wrap({ a: 1 }).its('a').as('one');
    cy.get('@one');
    cy.contains('there').as('link');
    cy.get('@link').click({ force: true });
    cy.log('words', 1);
    cy.task('double', 2);
    cy.setCookie('a', '1');
    cy.getCookie('a');
    cy.viewport(500, 400);
    cy.readFile('package.json', { log: true }).its('private');
    if (Number.parseInt(Cypress.version, 10) < 16) cy.exec('echo words');
    cy.title();
    cy.url();
    cy.scrollTo('bottom', { ensureScrollable: false });
    // What the log has yet to say waits for the clock too.
    cy.wait(50, { log: false });
    cy.clock();
    cy.tick(5);
  }, 0);
  says('assertions', () => {
    cy.get('#send').should('have.text', 'Send').and('contain.text', 'en').and('have.html', 'Send').and('have.attr', 'id', 'send').and('have.attr', 'id');
    cy.get('#send').should('have.prop', 'tagName', 'BUTTON').and('have.css', 'display', 'inline-block').and('have.id', 'send').and('not.have.class', 'none');
  });
  says('more assertions', () => {
    cy.get('#send').should('be.visible').and('be.enabled').and('not.be.disabled').and('not.be.hidden').and('exist').and('have.length', 1).and('contain', 'Send').and('not.have.attr', 'title');
    cy.get('.p').should('have.length', 2);
    cy.get('#f').should('have.descendants', 'input');
    cy.wrap({ a: 1 }).should('have.property', 'a', 1);
    cy.wrap([1, 2]).should('include', 1).and('have.length.above', 1).and('deep.equal', [1, 2]);
    cy.wrap('word').should('match', /w/).and('be.a', 'string').and('not.be.empty');
    cy.then(() => { expect(1, 'one').to.equal(1); assert.isOk(true, 'is ok'); expect(null).to.be.null; });
  });
  it('errors of assertions', () => {
    show(PAGE);
    cy.get('#send').then(($send) => {
      for (const [name, ...given] of [['text', 'x'], ['html', 'x'], ['value', 'x'], ['attr', 'id', 'x'], ['attr', 'none'], ['prop', 'id', 'x'], ['css', 'display', 'x'], ['class', 'x'], ['id', 'x'], ['length', 3]]) {
        try {
          expect($send).to.have[name](...given);
        } catch (error) {
          note(`${name} ${given}`, [told(error), told(error.expected), told(error.actual), error.showDiff]);
        }
      }
    });
  });
  says('commands that change something', () => {
    cy.get('#part').rightclick();
    cy.get('#part').dblclick({ force: true });
    cy.get('#part').trigger('mouseover');
    cy.get('#part').scrollIntoView();
    cy.get('input').clear();
    cy.get('input').focus().blur();
    cy.fixture('user.json').then(() => {});
    cy.writeFile('cypress/written/details.txt', 'x');
    cy.getCookies();
    cy.clearCookie('none');
    cy.clearCookies();
    cy.clearLocalStorage();
    cy.window();
    cy.document();
    cy.location('pathname');
    cy.hash();
    cy.focused().should('not.exist');
    cy.get('a').each(() => {});
    cy.get('a').filter('#to').parent().find('input').should('have.value', '');
    cy.screenshot('details', { capture: 'viewport' });
    cy.get('#f').submit();
  });
  says('doubles', () => {
    const one = { a: (x) => x };
    cy.stub(one, 'a').as('a').returns(2);
    cy.spy();
    cy.then(() => { one.a(3); one.a('x', { b: 1 }); });
  });
  describe('what fails', () => {
    let heard;
    // Cypress tells how an entry ended a little after the test has failed.
    afterEach(() => { cy.wait(100, { log: false }).then(() => heard().filter(({ began }) => began.text !== undefined).forEach((entry, index) => note(`entry ${index}`, entry))); });
    for (const [title, run] of Object.entries({
      'an element': () => cy.get('.none', { timeout: 20 }),
      'a press': () => cy.get('.p').click(),
      'an assertion': () => cy.get('#f', { timeout: 20 }).should('have.class', 'two'),
      'a callback': () => cy.then(() => { throw new Error('mine'); }),
      'a task': () => cy.task('breaks'),
      'a request': () => cy.request('/api/status/500'),
      'a page': () => cy.visit('/page-status/500'),
    'a session that cannot be made': () => cy.session('none', () => { cy.get('.none', { timeout: 20 }); }),
    'a session that is asked for wrongly': () => cy.session('wrong', () => {}, { validate: 'text' }),
    'a session that is never good': () => cy.session('never', () => { cy.setCookie('s', '1'); }, { validate: () => { cy.getCookie('none', { timeout: 500 }).should('exist'); } }),
    'a session that is refused': () => cy.session('refused', () => { cy.setCookie('s', '1'); }, { validate: () => Promise.resolve(false) }),
    'a session that a command refuses': () => cy.session('refused by a command', () => { cy.setCookie('s', '1'); }, { validate: () => { cy.wrap(false); } }),
    })) {
      it(title, () => {
        show(PAGE);
        cy.then(() => {
          heard = listen(Cypress);
          cy.on('fail', (error) => { note('failure', told(error)); return false; });
          run();
        });
      });
    }
  });
  describe('the fields', () => {
    let fields;
    const kind = (value) => (value === null || ['boolean', 'number'].includes(typeof value) ? value : typeof value);
    const keep = (given) => {
      if (!['get', 'route'].includes(given.name)) return;
      const { name, ...more } = given;
      const isHook = given.hookId !== given.testId;
      fields[`${name}${isHook ? ' in a hook' : ''} ${given.ended ? 'after' : 'before'}`] = Object.fromEntries(Object.entries(more).sort().map(([key, value]) => [key, key === 'hookId' ? String(value) : key === 'defaultCollapsedState' ? value : /Timestamp|viewport/.test(key) ? typeof value : kind(value)]));
    };
    beforeEach(() => { fields = {}; show(PAGE); cy.on('log:added', keep); cy.on('log:changed', keep); cy.get('#f'); });
    it('of an entry', () => { cy.get('.p'); cy.intercept('/x'); cy.wait(50, { log: false }).then(() => Object.entries(fields).sort().forEach((one) => note(...one))); });
  });
  says('words of a plugin', () => {
    cy.then(() => {
      const log = Cypress.log({ name: 'mine', displayName: 'MINE', message: 'words', autoEnd: false, consoleProps: () => ({ a: 1 }), renderProps: () => ({ indicator: 'bad', message: 'shown' }) });
      log.set('message', 'others').snapshot('before').set({ more: 1 });
      log.end();
      note('read', [told(log.get('consoleProps')), told(log.get('consoleProps')?.()), told(log.get('renderProps')), Object.keys(log.toJSON()).includes('consoleProps'), log.get('ended')]);
      Cypress.log({ name: 'wrong' }).error(new Error('mine'));
      Cypress.log({ name: 'bare', type: 'parent', $el: Cypress.$('body'), message: [1, { a: 2 }, [3]] });
    });
  });
});
