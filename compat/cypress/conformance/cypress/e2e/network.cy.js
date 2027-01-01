/** Asks from the page, and writes the answer into it. */
const ask = (url, options = {}) =>
  cy.window({ log: false }).then({ timeout: 5000 }, (win) =>
    win.fetch(url, options).then(async (response) => ({ status: response.status, body: await response.text(), type: response.headers.get('content-type'), x: response.headers.get('x-given') }), (error) => ({ failed: error.name })),
  );
/** The same without waiting for it. */
const start = (url, options) => cy.window({ log: false }).then((win) => { win.fetch(url, options).catch(() => {}); });

describe('intercepting', () => {
  beforeEach(() => show('<p>x</p>'));

  it('only looks', () => {
    cy.intercept('/api/users').as('users');
    ask('/api/users').then((answer) => note('answer', answer.body));
    cy.wait('@users').then((found) => {
      note('request', [found.request.method, found.request.url.replace(/:\d+/, ''), found.request.body]);
      note('response', [found.response.statusCode, found.response.statusMessage, found.response.body]);
      note('keys', [Object.keys(found).sort(), Object.keys(found.request).sort(), Object.keys(found.response).sort()]);
      note('state', found.state);
    });
  });

  it('answers instead', () => {
    cy.intercept('GET', '/api/a', { statusCode: 201, body: { made: 'up' }, headers: { 'x-given': 'h' } });
    cy.intercept('GET', '/api/b', 'only text');
    cy.intercept('GET', '/api/c', { fixture: 'user.json' });
    cy.intercept('GET', '/api/d', [1, 2]);
    cy.intercept('GET', '/api/e', { any: 'object' });
    cy.intercept('GET', '/api/f', { fixture: 'words.txt' });
    cy.intercept('GET', '/api/g', { statusCode: 404 });
    cy.intercept('GET', '/api/h', { body: '<b>x</b>' });
    cy.intercept('GET', '/api/i', '');
    for (const one of 'abcdefghi') ask(`/api/${one}`).then((answer) => note(one, answer));
  });

  it('answers with a function', () => {
    cy.intercept('POST', '/api/echo', (req) => {
      note('given', [req.method, req.body, typeof req.headers, req.query]);
      req.reply({ statusCode: 202, body: { you: req.body.a } });
    });
    cy.intercept('GET', '/api/short', (req) => req.reply('text'));
    cy.intercept('GET', '/api/status', (req) => req.reply(418, { tea: true }, { 'x-given': 'pot' }));
    cy.intercept('GET', '/api/fixture', (req) => req.reply({ fixture: 'user.json' }));
    ask('/api/echo?q=1&q2=b', { method: 'POST', body: '{"a":5}', headers: { 'content-type': 'application/json' } }).then((answer) => note('answer', answer));
    ask('/api/echo', { method: 'POST', body: '{"a":5}', headers: { 'content-type': 'application/json' } }).then((answer) => note('answer', answer));
    ask('/api/short').then((answer) => note('short', answer));
    ask('/api/status').then((answer) => note('status', answer));
    ask('/api/fixture').then((answer) => note('fixture', answer));
  });

  it('changes what is sent', () => {
    cy.intercept('/api/echo*', (req) => {
      req.headers['x-given'] = 'added';
      req.body = 'changed';
      req.query.more = '1';
    });
    ask('/api/echo?a=1', { method: 'POST', body: 'first' }).then(({ body }) => {
      const { url, headers, body: sent } = JSON.parse(body);
      note('sent', [url, headers['x-given'], sent]);
    });
  });

  it('changes what comes back', () => {
    cy.intercept('/api/users', (req) => {
      req.continue((res) => {
        note('came', [res.statusCode, res.body.length]);
        res.body[0].name = 'Grace';
        res.headers['x-given'] = 'res';
      });
    });
    cy.intercept('/api/open', (req) => req.reply((res) => res.send(203, { changed: true })));
    cy.intercept('/api/count*', (req) => { req.on('response', (res) => { res.body = { count: 'many' }; }); });
    ask('/api/users').then((answer) => note('answer', answer));
    ask('/api/open').then((answer) => note('sent', answer));
    ask('/api/count?key=k').then((answer) => note('on response', answer));
  });

  it('matches addresses', () => {
    const matchers = {
      glob: ['/api/m1/*', '/api/m1/x', '/api/m1/x/y'],
      deep: ['/api/m2/**', '/api/m2/x', '/api/m2/x/y'],
      middle: ['**/m3', '/api/m3', '/api/m3/x'],
      query: ['/api/m4?a=*', '/api/m4?a=1', '/api/m4'],
      'without query': ['/api/m5', '/api/m5?a=1', '/api/m5'],
      regex: [/\/m6\/\d+$/, '/api/m6/12', '/api/m6/ab'],
      start: ['/api/m7', '/api/m7/more', '/api/m7'],
      braces: ['/api/{m8,m9}', '/api/m8', '/api/m9'],
      pathname: [{ pathname: '/api/n1' }, '/api/n1?x=1', '/api/n1/y'],
      'query object': [{ pathname: '/api/n2', query: { a: '1' } }, '/api/n2?a=1&b=2', '/api/n2?a=2'],
      'query glob': [{ pathname: '/api/n3', query: { a: 'x*' } }, '/api/n3?a=xyz', '/api/n3?a=y'],
      method: [{ method: 'POST', url: '/api/n4' }, '/api/n4', '/api/n4'],
      headers: [{ url: '/api/n5', headers: { 'x-given': 'v' } }, '/api/n5', '/api/n5'],
      full: [`${location.origin}/api/n6`, '/api/n6', '/api/n6/x'],
      path: [{ path: '/api/n7?a=1' }, '/api/n7?a=1', '/api/n7?a=2'],
      hostname: [{ hostname: 'localhost', pathname: '/api/n8' }, '/api/n8', '/api/n8x'],
      'no slash': ['api/n9', '/api/n9', '/api/n9/x'],
    };
    for (const [name, [matcher, ...urls]] of Object.entries(matchers)) {
      cy.intercept(matcher, { body: 'mine' });
      for (const url of urls) ask(url).then(({ body }) => note(name, [url, body === 'mine']));
    }
  });

  it('asks the last one first', () => {
    const order = [];
    cy.intercept('/api/users', () => void order.push('first'));
    cy.intercept('/api/users', () => void order.push('second'));
    cy.intercept({ url: '/api/users', middleware: true }, () => void order.push('middleware'));
    ask('/api/users').then(() => note('order', order));
  });

  it('stops at an answer', () => {
    const order = [];
    cy.intercept('/api/users', () => void order.push('first'));
    cy.intercept('/api/users', (req) => { order.push('second'); req.reply('x'); });
    cy.intercept('/api/users', (req) => { order.push('third'); req.continue(); });
    ask('/api/users').then((answer) => note('order', [order, answer.body]));
  });

  it('counts', () => {
    cy.intercept({ url: '/api/users', times: 1 }, { body: 'once' });
    ask('/api/users').then(({ body }) => note('first', body));
    ask('/api/users').then(({ body }) => note('second', body));
  });

  it('breaks the connection', () => {
    cy.intercept('/api/gone', { forceNetworkError: true }).as('gone');
    cy.intercept('/api/destroyed', (req) => req.destroy());
    ask('/api/gone').then((answer) => note('gone', answer));
    ask('/api/destroyed').then((answer) => note('destroyed', answer));
    cy.wait('@gone').then((found) => note('error', [Boolean(found.error), found.state]));
  });

  it('takes its time', () => {
    cy.intercept('/api/late', { delay: 300, body: 'late' });
    cy.then(() => Date.now()).then((begin) => ask('/api/late').then(() => expect(Date.now() - begin).to.be.at.least(290)));
  });

  it('stands in for another origin', () => {
    cy.intercept('https://service.invalid/data', { body: { from: 'nowhere' } });
    ask('https://service.invalid/data').then((answer) => note('answer', answer));
    cy.intercept('PUT', 'https://service.invalid/put', { body: { put: true } }).as('put');
    ask('https://service.invalid/put', { method: 'PUT', headers: { 'content-type': 'application/json' }, body: '{}' }).then((answer) => note('put', answer));
  });

  it('names a request on the way', () => {
    cy.intercept('/api/echo*', (req) => {
      if (req.query.a === '1') req.alias = 'special';
    });
    start('/api/echo?a=2');
    start('/api/echo?a=1');
    cy.wait('@special').its('request.query').then((query) => note('query', query));
  });

  it('serves pages and files', () => {
    cy.intercept('/pictures/*', { fixture: 'dot.png' });
    cy.intercept('/made-up', { headers: { 'content-type': 'text/html' }, body: '<h1>Made up</h1><img id="i" src="/pictures/a.png">' });
    cy.visit('/made-up');
    cy.contains('h1', 'Made up');
    cy.get('#i').should(($i) => expect($i[0].naturalWidth).to.eq(1));
  });

  it('can be changed later', () => {
    cy.intercept('/api/v', { body: 'one' }).as('v');
    ask('/api/v').then(({ body }) => note('first', body));
    cy.intercept('/api/v', { body: 'two' }).as('v');
    ask('/api/v').then(({ body }) => note('second', body));
    cy.wait('@v').then(({ response }) => note('waited', response.body));
  });

  it('refuses a wrong answer', () => {
    failsWith('intercept');
    cy.intercept('/api/v', { statusCode: 'high' });
  });

  it('fails: a function that throws', () => {
    cy.intercept('/api/users', () => { throw new Error('in the handler'); });
    ask('/api/users');
    cy.wait(100);
  });

  it('fails: an assertion in a function', () => {
    cy.intercept('/api/users', (req) => { expect(req.method).to.equal('POST'); }).as('users');
    ask('/api/users');
    cy.wait('@users');
  });
});

describe('waiting for requests', () => {
  beforeEach(() => show('<p>x</p>'));

  it('takes them one after another', () => {
    cy.intercept('/api/echo*').as('echo');
    for (const n of [1, 2, 3]) ask(`/api/echo?n=${n}`);
    cy.wait('@echo').its('request.query.n').then((n) => note('first', n));
    cy.wait('@echo').its('request.query.n').then((n) => note('second', n));
    cy.get('@echo.all').should('have.length', 3);
    cy.get('@echo').its('request.query.n').then((n) => note('last', n));
    cy.get('@echo.1').its('request.query.n').then((n) => note('.1', n));
    cy.get('@echo.last').its('request.query.n').then((n) => note('.last', n));
  });

  it('takes several', () => {
    cy.intercept('/api/users').as('users');
    cy.intercept('/api/open').as('open');
    start('/api/users');
    start('/api/open');
    cy.wait(['@users', '@open']).then((all) => note('all', all.map(({ request }) => request.url.replace(/^.*\/api/, ''))));
    start('/api/users');
    start('/api/users');
    cy.wait(['@users', '@users']).should('have.length', 2);
  });

  it('takes each once, when several are waited for together', () => {
    cy.intercept('/api/users*').as('each');
    cy.window().then((win) => { win.fetch('/api/users?n=1'); win.fetch('/api/users?n=2'); });
    cy.wait(['@each', '@each']).then((all) => note('each', all.map(({ request }) => request.query.n).sort()));
  });
  it('gives up when none comes', () => {
    failsWith('No request ever occurred');
    cy.intercept('/api/never').as('never');
    cy.wait('@never', { timeout: 200 });
  });

  it('gives up when a second does not come', () => {
    failsWith('2nd request');
    cy.intercept('/api/users').as('users');
    start('/api/users');
    cy.wait('@users');
    cy.wait('@users', { timeout: 200 });
  });

  it('gives up when the answer does not come', () => {
    failsWith('response');
    cy.intercept('/api/slow*').as('slow');
    start('/api/slow?ms=1500');
    cy.wait('@slow', { responseTimeout: 200 });
  });

  it('refuses a name nobody gave', () => {
    failsWith('could not find a registered alias');
    cy.wait('@nobody');
  });

  it('refuses a name for something else', () => {
    failsWith('wait');
    cy.wrap(1).as('one');
    cy.wait('@one');
  });

  it('knows what has not come yet', () => {
    cy.intercept('/api/users').as('users');
    cy.get('@users').then((found) => note('nothing', found));
    cy.get('@users.all').should('have.length', 0);
  });

  it('sees forms and old requests', () => {
    cy.intercept('/api/echo').as('echo');
    cy.window().then((win) => {
      const request = new win.XMLHttpRequest();
      request.open('POST', '/api/echo');
      request.setRequestHeader('content-type', 'application/x-www-form-urlencoded');
      request.send('a=1&b=2');
    });
    cy.wait('@echo').its('request.body').then((body) => note('form body', body));
  });
});

describe('asking directly', () => {
  const said = (name) => (response) => note(name, [response.status, response.body, response.isOkStatusCode]);
  it('gets, posts and says how', () => {
    cy.request('/api/users').then(said('get'));
    cy.request('POST', '/api/echo', { a: 1 }).then(said('post object'));
    cy.request('POST', '/api/echo', 'text').then(said('post text'));
    cy.request({ url: '/api/echo', qs: { a: 1, b: 'x y' }, headers: { 'X-Given': 'h' } }).then(said('qs'));
    cy.request({ method: 'POST', url: '/api/echo', form: true, body: { a: 1, b: 'x y' } }).then(said('form'));
    cy.request({ url: '/api/echo', auth: { username: 'u', password: 'p' } }).then(said('auth'));
    cy.request({ url: '/api/echo', auth: { bearer: 'token' } }).then(said('bearer'));
    cy.request('/api/users').its('body').should('have.length', 2);
    cy.request('/text').then((response) => note('response', [Object.keys(response).sort(), response.body, response.statusText]));
  });
  it('follows', () => {
    cy.request('/redirect?to=/api/users').then((response) => note('followed', [response.status, response.redirects?.length]));
    cy.request({ url: '/redirect?to=/api/users', followRedirect: false }).then((response) => note('not followed', [response.status, response.redirectedToUrl?.replace(/:\d+/, '')]));
  });
  it('fails on a bad status', () => {
    failsWith('404');
    cy.request('/api/status/404');
  });
  it('may have a bad status', () => {
    cy.request({ url: '/api/status/500', failOnStatusCode: false }).then(said('500'));
  });
  it('fails without a server', () => {
    failsWith('request');
    cy.request({ url: 'http://localhost:1/', retryOnNetworkFailure: false });
  });
  it('needs an address', () => {
    failsWith('request');
    cy.request({});
  });
  it('is not intercepted', () => {
    cy.intercept('/api/users', { body: 'mine' });
    cy.request('/api/users').its('body').should('have.length', 2);
  });
});

describe('a request of a page that is left', () => {
  // Long enough that the old page is gone first, also on a slow machine.
  const later = (value) => new Promise((resolve) => setTimeout(resolve, 1000, value));
  const cases = {
    'that the server still thinks about': [1000, undefined],
    'that a test still thinks about': [0, () => later()],
    'that a test still thinks about, to see the answer': [0, (req) => later().then(() => { req.continue(() => {}); })],
    'that the server still thinks about, though a test wants to see the answer': [1000, (req) => { req.continue(() => {}); }],
    'whose answer a test still thinks about': [0, (req) => { req.continue(() => later()); }],
    'that a test answers late': [0, (req) => { req.reply({ delay: 1000, body: { slow: 'mine' } }); }],
  };
  for (const [index, [name, [ms, handler]]] of Object.entries(cases).entries()) {
    it(name, () => {
      const url = `/api/slow?key=left-${index}&ms=${ms}`;
      show('<p>old</p>');
      cy.intercept('/api/slow*', ...(handler ? [handler] : [])).as('answer');
      start(`${url}&from=old`);
      cy.wait(100);
      show('<p>new</p>');
      start(`${url}&from=new`);
      const about = ({ request, response, state, error }) => [request.url.split('from=')[1], state, response?.statusCode, response?.body, Boolean(error)];
      cy.wait(1500);
      cy.get('@answer.all').then((all) => { note('all', all.map(about)); });
      cy.request(`/api/counted?key=left-${index}`).its('body.count').then((count) => { note('reached the server', count); });
      cy.wait('@answer', { timeout: 1000 }).then((found) => { note('waited for', about(found)); });
      cy.wait('@answer', { timeout: 1000 }).then((found) => { note('then for', about(found)); });
    });
  }
});
