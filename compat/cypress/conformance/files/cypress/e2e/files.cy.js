const where = (name) => {
  cy.location().then(({ protocol, hostname, pathname, search, hash }) => { note(name, { protocol, hostname, pathname, search, hash }); });
  cy.title().then((title) => { note(`${name}, title`, title); });
};

describe('a page that is a file of the project', () => {
  for (const url of ['pages/first.html', '/pages/first.html', './pages/first.html', 'pages/first.html?a=1&b=x y#part', 'pages/deep/../first.html', 'pages/deep/', 'pages/deep']) {
    it(`opens ${url}`, () => {
      cy.visit(url);
      where('at');
    });
  }

  it('has its style and its script', () => {
    cy.visit('pages/first.html');
    cy.get('h1').should('have.attr', 'data-script', 'ran').and('have.css', 'color', 'rgb(1, 2, 3)');
  });

  it('is found from the project, not from the page before', () => {
    cy.visit('pages/deep/second.html');
    cy.visit('pages/first.html');
    where('at');
  });

  for (const id of ['relative', 'rooted']) {
    it(`has a link to another, ${id}`, () => {
      cy.visit('pages/first.html');
      cy.get(`#${id}`).click();
      cy.get('h1').should('have.text', 'second');
      where('at');
      cy.go('back');
      cy.get('h1').should('have.text', 'first');
    });
  }

  it('is changed before it loads', () => {
    cy.visit('pages/first.html', { onBeforeLoad: (win) => { win.given = 1; } }).its('given').should('equal', 1);
    where('at');
  });

  it('is asked for something with an option', () => {
    cy.visit('pages/first.html', { qs: { a: 'x y' }, timeout: 3000 });
    where('at');
  });

  it('is asked for by a request', () => {
    cy.visit('pages/deep/second.html');
    for (const url of ['pages/words.txt', '/pages/words.txt']) cy.request(url).then(({ status, body }) => { note(url, [status, body]); });
    failsWith('cy.request()');
    cy.request('/pages/missing.html');
  });

  it('keeps what a page stores', () => {
    cy.visit('pages/first.html').then((win) => {
      win.localStorage.setItem('a', '1');
      win.document.cookie = 'b=2';
    });
    cy.visit('pages/deep/second.html').then((win) => { note('stored', [win.localStorage.getItem('a'), win.document.cookie.includes('b=2')]); });
    cy.getCookie('b').then((cookie) => { note('cookie', [cookie?.value, cookie?.domain]); });
  });

  it('is answered by the test', () => {
    cy.intercept('/pages/first.html', '<title>Given</title><h1>given</h1>').as('first');
    cy.visit('pages/first.html');
    cy.wait('@first').then(({ request, response }) => { note('answer', [request.method, new URL(request.url).pathname, response.statusCode]); });
    where('at');
  });

  it('has no base in the config', () => {
    note('before', [Cypress.config('baseUrl'), Cypress.config('fileServerFolder') === Cypress.config('projectRoot')]);
    cy.visit('pages/first.html').then((win) => { note('origin', win.location.origin === location.origin); });
  });
});

describe('what is no page of the project', () => {
  it('a file that is not there', () => {
    failsWith('cy.visit()');
    cy.visit('pages/missing.html');
  });

  it('a file that is not there, and may be', () => {
    cy.visit('pages/missing.html', { failOnStatusCode: false });
    where('at');
  });

  it('a file that is no page', () => {
    failsWith('cy.visit()');
    cy.visit('pages/words.txt');
  });

  it('a request', () => {
    failsWith('cy.request()');
    cy.request('pages/first.html');
  });

  it('a server, after a file', () => {
    failsWith('cy.visit()');
    cy.visit('pages/first.html');
    cy.visit('http://localhost:4600/html?body=there');
  });

  it('a server, alone', () => {
    cy.visit('http://localhost:4600/html?body=there');
    cy.location('port').then((port) => { note('port', port); });
  });

  it('a file, after a server', () => {
    failsWith('cy.visit()');
    cy.visit('http://localhost:4600/html?body=there');
    cy.visit('pages/first.html');
    cy.title().then((title) => { throw new Error(`cy.visit() opened ${title}`); });
  });
});
