const storage = () => cy.window().then((win) => note('storage', [win.document.cookie, { ...win.localStorage }, { ...win.sessionStorage }]));

describe('every test starts clean', () => {
  it('leaves things behind', () => {
    show('<p>x</p>');
    cy.window().then((win) => {
      win.document.cookie = 'a=1';
      win.localStorage.setItem('l', '1');
      win.sessionStorage.setItem('s', '1');
    });
    storage();
  });
  it('finds no page', () => {
    cy.location('href').then((href) => note('href', href));
    cy.document().its('body').invoke('text').then((text) => note('has text', text.trim().length > 0));
  });
  it('finds nothing stored', () => {
    show('<p>x</p>');
    storage();
  });
});

describe('a block that shares its page', { testIsolation: false }, () => {
  it('opens it', () => {
    show('<p id="p">x</p>');
    cy.window().then((win) => {
      win.document.cookie = 'a=1';
      win.localStorage.setItem('l', '1');
      win.kept = true;
    });
  });
  it('still has it', () => {
    cy.get('#p').should('have.text', 'x');
    cy.window().its('kept').should('eq', true);
    storage();
  });
});

describe('and clean again after', () => {
  it('is', () => {
    cy.location('href').then((href) => note('href', href));
    show('');
    storage();
  });
});

describe('cookies', () => {
  it('are set, read and cleared', () => {
    cy.setCookie('a', '1').then((cookie) => note('set', cookie));
    cy.setCookie('b', '2', { path: '/x', httpOnly: true, secure: false, sameSite: 'lax' });
    cy.getCookie('a').then((cookie) => note('a', cookie));
    cy.getCookies().then((cookies) => note('all', cookies.map(({ name }) => name).sort()));
    cy.getCookie('none').then((cookie) => note('none', cookie));
    cy.getCookie('a').should('have.property', 'value', '1');
    cy.clearCookie('a').then((value) => note('cleared', value));
    cy.getCookie('a').should('be.null');
    cy.clearCookies();
    cy.getAllCookies().should('be.empty');
  });
  it('reach the server and come from it', () => {
    cy.setCookie('user', 'ada');
    cy.visit('/whoami');
    cy.contains('Hello ada');
    cy.request('/set-cookie?cookie=user%3Dalan;Path%3D/');
    cy.reload();
    cy.contains('Hello alan');
    cy.getCookie('user').its('value').should('eq', 'alan');
  });
  it('local storage is cleared on request', () => {
    show('');
    cy.window().then((win) => {
      win.localStorage.setItem('one', '1');
      win.localStorage.setItem('two', '2');
      win.sessionStorage.setItem('s', '1');
    });
    cy.getAllLocalStorage().then((all) => note('all', Object.values(all)));
    cy.clearLocalStorage('one').then((left) => note('left', { ...left }));
    cy.clearLocalStorage(/tw/).then((left) => note('left', { ...left }));
    cy.getAllSessionStorage().then((all) => note('session', Object.values(all)));
    cy.clearAllSessionStorage();
    cy.window().its('sessionStorage.length').should('eq', 0);
  });
});

describe('sessions', () => {
  let made = 0;
  const signIn = (name, options) =>
    cy.session(name, () => {
      made++;
      cy.visit('/set-cookie?cookie=' + encodeURIComponent(`user=${name}; Path=/`));
      cy.window().then((win) => win.localStorage.setItem('who', name));
    }, options);

  it('are made once', () => {
    signIn('ada');
    cy.location('href').then((href) => note('page after', href));
    cy.visit('/whoami');
    cy.contains('Hello ada');
    storage();
    cy.then(() => note('made', made));
  });
  it('are put back', () => {
    signIn('ada');
    cy.visit('/whoami');
    cy.contains('Hello ada');
    storage();
    cy.then(() => note('made', made));
  });
  it('are made for each name', () => {
    signIn('alan');
    cy.visit('/whoami');
    cy.contains('Hello alan');
    cy.then(() => note('made', made));
  });
  it('are made again when they are no longer valid', () => {
    let checks = 0;
    signIn('grace', { validate() { checks++; cy.wrap(1).should('eq', 1); } });
    cy.then(() => note('checks', checks));
  });
  it('fails: never valid', () => {
    signIn('nobody', { validate: () => false });
  });
  it('can have a list as name', () => {
    cy.session(['a', { b: 1 }], () => {});
    cy.wrap(1).then(() => note('ok', true));
  });
  it('can be forgotten', () => {
    cy.wrap(Cypress.session.clearAllSavedSessions());
    signIn('ada');
    cy.then(() => note('made', made));
  });
});
