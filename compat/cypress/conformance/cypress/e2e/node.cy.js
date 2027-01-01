const major = Number(Cypress.version.split('.')[0]);

describe('tasks', () => {
  it('give and take', () => {
    cy.task('double', 21).should('eq', 42);
    cy.task('nil').then((value) => note('null', value));
    cy.task('second').should('eq', 'another handler');
    cy.task('shape', { a: 1, b: undefined, c: [1] }).then((shape) => note('object', shape));
    cy.task('shape', [1]).then((shape) => note('list', shape));
    cy.task('shape').then((shape) => note('nothing', shape));
    cy.task('remember', 'x');
    cy.task('remembered').then((list) => note('remembered', list));
  });
  it('must say something', () => {
    failsWith('undefined');
    cy.task('nothing');
  });
  it('must exist', () => {
    failsWith('was not handled', 'double');
    cy.task('unknown');
  });
  it('may break', () => {
    failsWith('the task broke');
    cy.task('breaks');
  });
  it('may be rejected', () => {
    failsWith('the task rejected');
    cy.task('rejects');
  });
  it('have their time', () => {
    failsWith('timed out');
    cy.task('slow', 500, { timeout: 100 });
  });
  it('need a name', () => {
    failsWith('task');
    cy.task('');
  });
  it('know what happened', () => {
    cy.task('events').then((events) => note('events', events));
  });
});

describe('files', () => {
  it('are read', () => {
    cy.readFile('cypress/fixtures/user.json').should('deep.equal', { name: 'Ada', roles: ['admin', 'author'] });
    cy.readFile('cypress/fixtures/words.txt').should('eq', 'plain words\n');
    cy.readFile('cypress/fixtures/words.txt', 'base64').then((text) => note('base64', text));
    cy.readFile('cypress/fixtures/words.txt', null).then((buffer) => note('buffer', [Cypress.Buffer.isBuffer(buffer), buffer.length]));
    cy.readFile('cypress/fixtures/none.txt').should('not.exist');
  });
  it('must be there', () => {
    failsWith('readFile', 'none.txt');
    cy.readFile('cypress/fixtures/none.txt', { timeout: 100 });
  });
  it('are written', () => {
    cy.writeFile('cypress/downloads/a/b.txt', 'one').then((value) => note('gives', value));
    cy.writeFile('cypress/downloads/a/b.txt', ' two', { flag: 'a+' });
    cy.readFile('cypress/downloads/a/b.txt').should('eq', 'one two');
    cy.writeFile('cypress/downloads/a/c.json', { a: [1] });
    cy.readFile('cypress/downloads/a/c.json', 'utf8').then((value) => note('json', value));
    cy.readFile('cypress/downloads/a/c.json', null).then((buffer) => note('as text', buffer.toString()));
  });
  it('are awaited', () => {
    failsWith('expected');
    cy.readFile('cypress/fixtures/words.txt', { timeout: 200 }).should('include', 'other');
  });
});

describe('fixtures', () => {
  it('are read by what they are', () => {
    cy.fixture('user.json').then((user) => note('json', user));
    cy.fixture('user').its('name').should('eq', 'Ada');
    cy.fixture('words.txt').then((text) => note('text', text));
    cy.fixture('table.csv').then((text) => note('csv', text));
    cy.fixture('module.js').then((value) => note('js', value));
    cy.fixture('part.html').then((value) => note('html', value));
    cy.fixture('dot.png').then((value) => note('picture', value));
    cy.fixture('dot.png', 'binary').then((value) => note('binary', value.length));
    cy.fixture('dot.png', null).then((value) => note('buffer', Cypress.Buffer.isBuffer(value)));
  });
  it('are not shared', function () {
    cy.fixture('user').then((user) => { user.name = 'changed'; });
    cy.fixture('user').then((user) => note('again', user.name));
    cy.fixture('user').as('user').then(function () { note('this', this.user.name); });
  });
  it('must be there', () => {
    failsWith('fixture');
    cy.fixture('none.json');
  });
});

describe('settings', () => {
  it('are known', () => {
    const { defaultCommandTimeout, viewportWidth, viewportHeight, baseUrl, retries, testIsolation, pageLoadTimeout, responseTimeout, execTimeout, taskTimeout, fixturesFolder, scrollBehavior, waitForAnimations, animationDistanceThreshold } = Cypress.config();
    note('config', { defaultCommandTimeout, viewportWidth, viewportHeight, baseUrl: baseUrl.replace(/\d+$/, ''), retries, testIsolation, pageLoadTimeout, responseTimeout, execTimeout, taskTimeout, fixtures: fixturesFolder.split('/').slice(-2), scrollBehavior, waitForAnimations, animationDistanceThreshold });
    note('one', Cypress.config('defaultCommandTimeout'));
    note('browser', [Cypress.browser.family, Cypress.isBrowser('chrome'), Cypress.isBrowser({ family: 'chromium' }), Cypress.isBrowser('firefox'), Cypress.testingType]);
    note('platform', [Cypress.platform, Cypress.arch]);
    note('helpers', ['$', '_', 'Blob', 'Buffer', 'Promise', 'minimatch', 'sinon', 'dom', 'Commands', 'Cookies', 'Keyboard', 'Screenshot', 'ElementSelector', 'SelectorPlayground', 'moment', 'log', 'mocha', 'automation', 'session', 'require', 'expose', 'env', 'stop', 'currentTest', 'currentRetry', 'state', 'cy', 'Log', 'on', 'once', 'off', 'emit', 'ensure'].map((name) => [name, typeof Cypress[name]]));
    note('cy', ['now', 'state', 'on', 'once', 'off', 'emit', 'end', 'exec', 'env', 'press', 'hover', 'getByRole', 'getByText', 'prompt', 'pause', 'debug', 'mount', 'queue', 'timeout', 'retry', 'verifyUpcomingAssertions'].map((name) => [name, typeof cy[name]]));
    note('globals', ['chai', 'expect', 'assert', 'Mocha', 'mocha', 'xdescribe', 'xit', 'run', 'Buffer', 'process', 'global', '$', 'jQuery', '_', 'sinon'].map((name) => [name, typeof globalThis[name]]));
  });
  it('can be changed for a test', () => {
    Cypress.config('defaultCommandTimeout', 1234);
    note('now', Cypress.config('defaultCommandTimeout'));
  });
  it('are as before', () => note('back', Cypress.config('defaultCommandTimeout')));
  it('may be given with a test', { defaultCommandTimeout: 77, viewportWidth: 500 }, () => {
    note('now', Cypress.config('defaultCommandTimeout'));
    show('');
    cy.window().then((win) => note('width', win.innerWidth));
  });
  it('some cannot be changed', () => {
    failsWith('');
    Cypress.config('chromeWebSecurity', false);
  });
  if (major >= 16) {
    it('are asked for or shown', () => {
      cy.env(['fromEnv', 'nested', 'none']).then((env) => note('env', env));
      note('shown', [Cypress.expose('shown'), Cypress.expose('none')]);
    });
  } else {
    it('have an environment', () => {
      note('env', [Cypress.env('fromEnv'), Cypress.env('nested'), Cypress.env('none'), Cypress.env('FROM_SHELL')]);
      Cypress.env('added', 1);
      note('added', Cypress.env('added'));
    });
    it('run programs', () => {
      cy.exec('echo out; echo err >&2').then((result) => note('exec', result));
      cy.exec('exit 3', { failOnNonZeroExit: false }).then((result) => note('failed', result));
    });
    it('say when a program fails', () => {
      failsWith('exec');
      cy.exec('echo bad >&2; exit 3');
    });
  }
});

describe('own commands', () => {
  it('are used like the others', () => {
    show('<button id="b" onclick="this.textContent = Number(this.textContent) + 1">0</button>');
    cy.byId('b').pressTwice().should('have.text', '2');
    cy.wrap('hey').shout().should('eq', 'hey!');
    cy.wrap('hey').shout('?').should('eq', 'hey?');
    cy.either().should('eq', 'without');
    cy.wrap(1).either().should('eq', 'with');
    cy.plainValue().should('eq', 42);
    cy.later().should('eq', 'later');
    cy.one().should('eq', 1);
    cy.title().should('eq', 'Page');
  });
  it('need the right subject', () => {
    failsWith('pressTwice');
    cy.wrap('text').pressTwice();
  });
  it('need a subject', () => {
    failsWith('child');
    cy.then(() => cy.shout());
  });
  it('can replace others', () => {
    Cypress.Commands.overwrite('log', (original, ...words) => {
      note('log', words);
      return original(...words);
    });
    cy.log('hello', 1);
    Cypress.Commands.overwrite('type', (original, subject, text, options) => original(subject, `${text}!`, options));
    show('<input>');
    cy.get('input').type('a').should('have.value', 'a!');
  });
  it('can be queries', () => {
    let turns = 0;
    Cypress.Commands.addQuery('textOf', function (selector, options = {}) {
      this.set('timeout', options.timeout);
      const find = cy.now('get', selector, options);
      return (subject) => { turns++; return find(subject).text(); };
    });
    show('<p id="a">1</p><script>setTimeout(() => { a.textContent = 2 }, 150)</script>');
    cy.textOf('#a').should('eq', '2').then(() => expect(turns).to.be.greaterThan(1));
    Cypress.Commands.addQuery('getById', (id) => cy.now('get', `#${id}`));
    cy.getById('a').should('have.text', '2');
    Cypress.Commands.overwriteQuery('focused', function (original, ...rest) { return original.apply(this, rest); });
    cy.focused().should('not.exist');
  });
  it('keep other names free', () => {
    failsWith('');
    Cypress.Commands.add('get', () => {});
  });
});

describe('pictures', () => {
  it('are taken', () => {
    show('<p>x</p>');
    cy.screenshot('mine', { onAfterScreenshot: ($el, details) => note('details', [$el.is('html') || $el.length, Object.keys(details).sort(), details.name, details.pixelRatio]) });
    cy.get('p').screenshot('part').then((value) => note('gives', value));
    cy.screenshot('viewport', { capture: 'viewport', overwrite: true });
    cy.readFile('cypress/screenshots/node.cy.js/mine.png', null).its('length').should('be.greaterThan', 100);
  });
});
