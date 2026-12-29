// Tests that go through a page of another origin, as for signing in. The application writes down what reached it at both.
const OTHER = 'http://127.0.0.1:4601';
const major = Number.parseInt(Cypress.version, 10);

const FORM = (test) => `<form method="post" action="/effect/sign-in?for=${test}&name=ada&to=${encodeURIComponent(`/effect/page?for=${test}&welcome`)}"><input id="name" name="name"><button id="enter">Enter</button></form>`;
const rule = (title, steps) =>
  it(title, () => {
    const test = title.replaceAll(' ', '-').replaceAll(':', '');
    const address = (body = '', at = '', more = '') => `${at}/effect/page?for=${test}${more}&body=${encodeURIComponent(body)}`;
    steps(test, address);
    cy.wait(200);
  });

describe('signing in elsewhere', () => {
  rule('signs in there and comes back', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { login: address(FORM(test)) } }, ({ login }) => {
      cy.visit(login);
      cy.get('#name').type('ada');
      cy.get('#enter').click();
      cy.location('search').should('include', 'welcome');
      cy.window().then((win) => win.ask('/effect/asked?for=signs-in-there-and-comes-back'));
    });
    cy.visit(address());
    cy.origin(OTHER, { args: { again: address('', '', '&again') } }, ({ again }) => { cy.visit(again); });
  });
  rule('is led there by a link', (test, address) => {
    cy.visit(address(`<a id="a" href="${address('<button id="b">x</button>', OTHER).replaceAll('"', '&quot;')}">there</a>`));
    cy.get('#a').click();
    cy.origin(OTHER, () => {
      cy.get('#b').click();
      cy.get('#b').should('have.text', 'x');
    });
  });
  rule('is led back', (test, address) => {
    const back = `http://localhost:4600${address('<button id="c">back</button>')}`;
    cy.visit(address());
    cy.origin(OTHER, { args: { there: address(`<a id="a" href="${back.replaceAll('"', '&quot;')}">back</a>`) } }, ({ there }) => {
      cy.visit(there);
      cy.get('#a').click();
    });
    cy.get('#c').click();
  });
  rule('keeps a session made there', (test, address) => {
    const signIn = () =>
      cy.session([test], () => {
        cy.origin(OTHER, { args: { login: address(FORM(test)) } }, ({ login }) => {
          cy.visit(login);
          cy.get('#enter').click();
          cy.location('search').should('include', 'welcome');
          cy.window().then((win) => win.localStorage.setItem('who', 'ada'));
        });
      });
    signIn();
    cy.visit(address());
    signIn();
    cy.visit(address());
    cy.origin(OTHER, { args: { again: address('', '', '&again') } }, ({ again }) => { cy.visit(again); });
  });
  rule('stores things there', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { there: address() } }, ({ there }) => {
      cy.visit(there);
      cy.window().then((win) => {
        win.localStorage.setItem('l', '1');
        win.sessionStorage.setItem('s', '1');
        win.document.cookie = 'script=1; path=/';
      });
      cy.reload();
    });
    cy.getAllLocalStorage().then((all) => note('local', all));
  });
  rule('finds nothing stored there', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { there: address() } }, ({ there }) => { cy.visit(there); });
  });
});

describe('what goes in and out', () => {
  rule('gives and takes values', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { list: [1, { a: 2 }], date: new Date(0) } }, ({ list, date }) => cy.wrap({ list, year: date.getUTCFullYear() })).then((value) => note('value', value));
    cy.origin(OTHER, () => 'plain').then((value) => note('plain', value));
    cy.origin(OTHER, () => {}).then((value) => note('nothing', value));
    cy.origin(OTHER, () => ({ made: location.origin, app: Cypress.config('baseUrl') })).then((value) => note('where', value));
  });
  rule('does not give an element', (test, address) => {
    cy.visit(address());
    failsWith('could not serialize');
    cy.origin(OTHER, { args: { there: address('<p id="p">p</p>') } }, ({ there }) => {
      cy.visit(there);
      cy.get('#p');
    }).then((subject) => subject.text());
  });
  rule('changes settings', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { there: address() } }, ({ there }) => {
      Cypress.config('defaultCommandTimeout', 1234);
      cy.viewport(500, 300);
      cy.visit(there);
    });
    cy.visit(address()).then(() => note('timeout', Cypress.config('defaultCommandTimeout')));
  });
  rule('does not know what the test holds', (test, address) => {
    const held = 1;
    cy.visit(address());
    failsWith('held is not defined');
    cy.origin(OTHER, () => { cy.wrap(held); });
  });
  rule('brings a helper', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, () => {
      const { readable } = Cypress.require('../support/readable');
      return readable('name');
    }).then((value) => note('helped', value));
  });
});

const SET = ['plain=1; Path=/', 'lax=1; Path=/; SameSite=Lax', 'strict=1; Path=/; SameSite=Strict', 'none=1; Path=/; SameSite=None; Secure', 'hidden=1; Path=/; HttpOnly', 'below=1; Path=/effect', 'usual=1', 'elsewhere=1; Domain=example.com', 'gone=1; Path=/; Max-Age=0']
  .map((line) => `&header=${encodeURIComponent(`set-cookie: ${line}`)}`).join('');
const link = (id, url) => `<a id="${id}" href="${url.replaceAll('"', '&quot;')}">${id}</a>`;

describe('cookies of the other origin', () => {
  rule('gets back each kind of cookie', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { test, first: address(link('next', address()), '', SET), again: address('', '', '&again') } }, ({ test, first, again }) => {
      cy.visit(first);
      cy.get('#next').click();
      cy.get('#next').should('not.exist');
      cy.window().then((win) => win.ask(`/effect/asked?for=${test}`));
      cy.window().then((win) => win.ask(`/effect/asked?for=${test}&without`, { credentials: 'omit' }));
      cy.visit(again);
      cy.getCookies().then((all) => all.map(({ name }) => name).sort());
    }).then((names) => note('names', names));
  });
  rule('sends them when a link leads there', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { first: address('', '', SET) } }, ({ first }) => { cy.visit(first); });
    cy.visit(address(link('there', address('', OTHER))));
    cy.get('#there').click();
    cy.origin(OTHER, () => { cy.location('port').should('eq', '4601'); });
  });
  rule('sends them when a form leads there', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { first: address('', '', SET) } }, ({ first }) => { cy.visit(first); });
    cy.visit(address(`<form method="post" action="${address('', OTHER)}"><button id="there">there</button></form>`));
    cy.get('#there').click();
    cy.origin(OTHER, () => { cy.location('port').should('eq', '4601'); });
  });
  rule('reads what a script has set', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { test, first: address() } }, ({ test, first }) => {
      cy.visit(first);
      cy.window().then((win) => {
        win.document.cookie = 'one=1; path=/';
        win.document.cookie = 'two=2; path=/; samesite=strict';
        win.document.cookie = 'three=3; path=/; httponly';
        win.reach(win.document.cookie.split('; ').filter((one) => !one.startsWith('__cypress')).sort().join('; '));
        return win.ask(`/effect/asked?for=${test}`);
      });
      cy.window().then((win) => {
        win.document.cookie = 'one=; path=/; max-age=0';
        return win.ask(`/effect/asked?for=${test}&later`);
      });
    });
  });
  rule('clears them', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { first: address('', '', SET), again: address('', '', '&again') } }, ({ first, again }) => {
      cy.visit(first);
      cy.clearCookies();
      cy.visit(again);
    });
  });
  rule('changes a request that carries them', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { test, first: address('', '', SET) } }, ({ test, first }) => {
      cy.intercept('/effect/asked*', (request) => { request.headers['x-given'] = 'more'; }).as('asked');
      cy.visit(first);
      cy.window().then((win) => win.ask(`/effect/asked?for=${test}`));
      cy.wait('@asked');
    });
  });
});

describe('requests', () => {
  rule('answers requests of that page', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { there: address(), test } }, ({ there, test }) => {
      cy.intercept('/effect/asked*', { body: 'made up' }).as('asked');
      cy.visit(there);
      cy.window().then((win) => win.ask(`/effect/asked?for=${test}`));
      cy.wait('@asked').its('response.body').should('eq', 'made up');
    });
  });
  rule('answers them from outside', (test, address) => {
    cy.intercept('/effect/asked*', { body: 'made up outside' }).as('asked');
    cy.visit(address());
    cy.origin(OTHER, { args: { there: address(), test } }, ({ there, test }) => {
      cy.visit(there);
      cy.window().then((win) => win.ask(`/effect/asked?for=${test}`));
    });
    cy.wait('@asked').its('response.body').should('eq', 'made up outside');
  });
});

describe('what goes wrong', () => {
  rule('fails: a command there', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { there: address() } }, ({ there }) => {
      cy.visit(there);
      cy.get('#none', { timeout: 200 });
    });
  });
  rule('fails: an assertion there', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, () => { expect(1).to.equal(2); });
  });
  rule('fails: that page throws', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { there: address('<button id="b" onclick="throw new Error(\'thrown there\')">x</button>') } }, ({ there }) => {
      cy.visit(there);
      cy.get('#b').click();
      cy.wait(100);
    });
  });
  rule('forgives a page that throws', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { there: address('<button id="b" onclick="throw new Error(\'thrown there\')">x</button>') } }, ({ there }) => {
      cy.on('uncaught:exception', () => false);
      cy.visit(there);
      cy.get('#b').click();
      cy.wait(100);
    });
  });
  // Nobody has asked for that origin yet when its page throws.
  rule('page that throws before it is asked for', (test, address) => {
    cy.visit(address(`<a id="a" href="${address('<script>throw new Error("early")</script>', OTHER).replaceAll('"', '&quot;')}">there</a>`));
    cy.get('#a').click();
    cy.wait(300);
  });
  rule('refuses its own origin', (test, address) => {
    cy.visit(address());
    failsWith('different origin than top');
    cy.origin('http://localhost:4600', () => {});
  });
  rule('refuses what it cannot copy', (test, address) => {
    cy.visit(address());
    failsWith('structured clone');
    cy.origin(OTHER, { args: { fn: () => 1 } }, () => {});
  });
  rule('refuses one inside another', (test, address) => {
    cy.visit(address());
    failsWith('cy.origin');
    cy.origin(OTHER, () => { cy.origin('http://localhost:4601', () => {}); });
  });
  if (major < 14) rule('means a whole site', (test, address) => {
    cy.visit(address());
    cy.origin('127.0.0.1:4601', () => {});
  });
});
