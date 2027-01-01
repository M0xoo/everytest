// What a component test finds around it, whatever its framework.
export const place = () => {
  it('knows where it is', () => {
    const { testingType, spec } = Cypress;
    note('spec', { name: spec.name, relative: spec.relative, type: spec.specType });
    note('testing type', testingType);
    note('windows', { isTop: window === window.top, isParentTop: window.parent === window.top, isCypressShared: window.Cypress === window.parent.Cypress });
    note('page', [location.pathname, location.search, document.title, document.compatMode]);
    note('body', document.body.innerHTML.replace(/<script[\s\S]*?<\/script>/g, '<script>').replace(/\s+/g, ' '));
    note('settings', Object.fromEntries(['viewportWidth', 'viewportHeight', 'testIsolation', 'specPattern', 'supportFile', 'indexHtmlFile', 'baseUrl'].map((name) => [name, Cypress.config(name) ?? null]).map(([name, value]) => [name, typeof value === 'string' ? value.replace(/^.*\/components\//, '') : value])));
    note('base url is the page', [Cypress.config('baseUrl') === location.origin, Cypress.config('devServerPublicPathRoute') ?? null]);
    note('size', [innerWidth, innerHeight]);
    note('globals', ['cy', 'Cypress', 'describe', 'expect', 'assert', 'chai', 'Mocha', '$', 'jQuery', '_', 'process', 'global', 'Buffer'].map((name) => [name, typeof window[name]]));
    cy.window().then((one) => note('cy.window is ours', one === window));
    cy.document().then((one) => note('cy.document is ours', one === document));
    cy.location('pathname').then((text) => note('cy.location', text));
    cy.url().then((text) => note('cy.url is ours', text === location.href));
    cy.title().then((text) => note('cy.title', text));
    cy.get('#around').then(($one) => note('outside of the component', $one.text()));
    cy.root().then(($one) => note('cy.root', $one[0].localName));
  });

  it('knows what the bundler says', () => {
    note('define', __BUILT__);
    note('mode', import.meta.env ? [import.meta.env.MODE, import.meta.env.DEV, import.meta.env.PROD, import.meta.env.BASE_URL] : null);
    note('NODE_ENV', typeof process === 'undefined' ? null : process.env.NODE_ENV);
  });

  it('asks for a public file, and for one that is not there', () => {
    cy.wrap(null).then(() => fetch('/public.txt').then((answer) => answer.text().then((text) => note('public', [answer.status, text.slice(0, 30)]))));
    cy.wrap(null).then(() => fetch('/not/there.json').then((answer) => answer.text().then((text) => note('not there', [answer.status, answer.headers.get('content-type'), /data-cy-root/.test(text)]))));
  });

  it('asks for what only a server of its own would have', () => {
    for (const path of ['/told.js', '/effect/next']) {
      cy.wrap(null).then(() => fetch(path).then((answer) => note(path, [answer.status, answer.headers.get('x-own')])));
    }
  });

  it('answers requests of the page', () => {
    cy.intercept('/api/name', { body: { name: 'from the test' } }).as('name');
    cy.wrap(null).then(() => fetch('/api/name').then((answer) => answer.json())).then((body) => note('answer', body));
    cy.wait('@name').its('request.url').then((url) => note('asked', url.replace(location.origin, '')));
  });

  it('keeps what it stored', () => {
    localStorage.setItem('kept', 'yes');
    sessionStorage.setItem('kept', 'yes');
    document.cookie = 'kept=yes';
    window.kept = 'yes';
    document.body.dataset.kept = 'yes';
    document.querySelector('#around').textContent = 'changed';
    cy.viewport(300, 200).then(() => note('size', [innerWidth, innerHeight]));
  });
  it('in the next test', () => {
    note('kept', [localStorage.getItem('kept'), sessionStorage.getItem('kept'), document.cookie.includes('kept'), window.kept ?? null, document.body.dataset.kept ?? null, document.querySelector('#around').textContent]);
    note('size', [innerWidth, innerHeight]);
    note('events', window.events.slice(-12));
  });

  for (const [name, command] of Object.entries({
    'cy.visit': () => cy.visit('/'),
    'cy.origin': () => cy.origin('http://localhost:4601', () => {}),
    'cy.session': () => cy.session('one', () => {}),
  })) {
    it(`may it call ${name}`, () => {
      failsWith();
      command();
      cy.then(() => note('went on', true));
    });
  }
  // `cy.reload` loads the file with the tests again, which begins anew, without an end.

  it('may switch off what keeps tests apart', { testIsolation: false }, () => note('went on', Cypress.config('testIsolation')));
  it('runs behind that', () => {});
};
