// Each command that changes something, once and twice. What counts is not said here: the application writes down what reached it
// (witness.mjs), and compare.mjs asks for the same from both tools, and for less from a build in which the command does nothing.
const major = Number.parseInt(Cypress.version, 10);

const FORM = `
  <form id="form" action="/effect/sent"><input type="hidden" name="for" value="FOR"><input name="text" value="sent"></form>
  <input id="field" value="old"><input id="next"><input id="box" type="checkbox" value="1"><input id="other" type="checkbox" value="2" checked>
  <input id="third" type="checkbox" value="3" checked><input id="file" type="file" multiple>
  <select id="menu"><option value="a">First</option><option value="b">Second</option><option value="c">Third</option></select>
  <button id="press">Press</button><div id="shape" style="width:80px;height:40px;background:teal"></div>
  <div id="area" style="width:100px;height:50px;overflow:auto"><p style="width:900px;height:900px">long</p></div>
  <div style="height:3000px"></div><p id="deep">deep</p><div style="height:2000px"></div>`;
const at = (path, test, more = '') => `/effect/${path}?for=${test}${more}`;
const open = (test, more) => cy.visit(at('page', test, `&body=${encodeURIComponent(FORM.replace('FOR', test))}${more ?? ''}`));

/** `first` is all of a test, and with `second` it is the other one. */
const effect = (command, first, second, { before = () => {}, after = () => {}, since = 0, until = Infinity } = {}) => {
  if (major < since || major > until) return;
  describe(command, () => {
    for (const [title, steps] of [['once', [first]], ['twice', [first, second]]]) {
      it(title, () => {
        const test = `${command}-${title}`;
        before(test);
        for (const step of steps) step(test);
        after(test);
        // The page has the time to tell.
        cy.wait(150);
      });
    }
  });
};
const onPage = { before: (test) => open(test) };
const thenOpened = (before) => ({ before, after: (test) => open(test) });

effect('visit', (test) => cy.visit(at('page', test, '&a=1')), (test) => cy.visit({ url: at('page', test, '&a=2'), method: 'POST', body: { b: 'c' }, headers: { 'x-given': 'yes' } }));
effect('reload', () => cy.reload(), () => cy.reload(true), onPage);
effect('go', () => cy.go('back'), () => cy.go(1), { before: (test) => (open(test, '&a=1'), open(test, '&a=2')) });
effect('viewport', () => cy.viewport(600, 400), () => cy.viewport('iphone-x', 'landscape'), onPage);

effect('click', () => cy.get('#press').click(), () => cy.get('#box').click('left', { ctrlKey: true }), onPage);
effect('dblclick', () => cy.get('#press').dblclick(), () => cy.get('#press').dblclick(), onPage);
effect('rightclick', () => cy.get('#press').rightclick(), () => cy.get('#press').rightclick(), onPage);
effect('type', () => cy.get('#field').type('aB{enter}'), () => cy.get('#field').type('{selectall}c{leftArrow}d'), onPage);
effect('press', () => cy.press('Tab'), () => cy.press('Tab'), { before: (test) => (open(test), cy.get('#field').focus()), since: 15 });
effect('clear', () => cy.get('#field').clear(), () => cy.get('#field').clear(), onPage);
effect('check', () => cy.get('#box').check(), () => cy.get('input[type=checkbox]').check(['1', '3']), { before: (test) => (open(test), cy.get('#third').uncheck()) });
effect('uncheck', () => cy.get('#other').uncheck(), () => cy.get('#third').uncheck(), onPage);
effect('select', () => cy.get('#menu').select('Second'), () => cy.get('#menu').select('c'), onPage);
effect('selectFile', () => cy.get('#file').selectFile('cypress/fixtures/words.txt'), () => cy.get('#file').selectFile(['cypress/fixtures/user.json', { contents: Cypress.Buffer.from('made'), fileName: 'made.txt' }]), onPage);
effect('focus', () => cy.get('#field').focus(), () => cy.get('#next').focus(), onPage);
effect('blur', () => cy.get('#field').blur(), () => cy.get('#next').focus().blur(), { before: (test) => (open(test), cy.get('#field').focus()) });
effect('submit', () => cy.get('#form').submit(), (test) => (open(test), cy.get('#form').submit()), onPage);
effect('trigger', () => cy.get('#press').trigger('mousedown', { button: 2 }), () => cy.get('#press').trigger('made-up'), onPage);
effect('scrollTo', () => cy.get('#area').scrollTo(0, 200), () => (cy.wait(150), cy.get('#area').scrollTo('bottomRight')), onPage);
effect('scrollIntoView', () => cy.get('#deep').scrollIntoView(), () => (cy.wait(150), cy.get('#press').scrollIntoView()), onPage);
effect('invoke', () => cy.window().invoke('reach', 1), () => cy.window().invoke('reach', 2), onPage);
effect('then', () => cy.window().then((win) => { win.reach(1); }), () => cy.window().then((win) => { win.reach(2); }), onPage);
effect('each', () => cy.window().then((win) => cy.wrap([1, 2]).each((one) => { win.reach(one); })), () => cy.window().then((win) => cy.wrap([3]).each((one) => { win.reach(one); })), onPage);

effect('setCookie', () => cy.setCookie('a', '1'), () => cy.setCookie('a', '2'), thenOpened());
const cookies = () => (cy.setCookie('a', '1'), cy.setCookie('b', '2'), cy.setCookie('c', '3'));
effect('clearCookie', () => cy.clearCookie('a'), () => cy.clearCookie('b'), thenOpened(cookies));
effect('clearCookies', () => cy.clearCookies(), () => (cookies(), cy.clearCookies()), thenOpened(cookies));
effect('clearAllCookies', () => cy.clearAllCookies(), () => (cookies(), cy.clearAllCookies()), thenOpened(cookies));
const items = () => cy.window().then(({ localStorage: local, sessionStorage: session }) => {
  for (const name of ['one', 'two', 'three']) (local.setItem(name, '1'), session.setItem(name, '1'));
});
const withItems = thenOpened((test) => (open(test), items()));
effect('clearLocalStorage', () => cy.clearLocalStorage('one'), () => cy.clearLocalStorage(/^two/), withItems);
effect('clearAllLocalStorage', () => cy.clearAllLocalStorage(), () => (items(), cy.clearAllLocalStorage()), withItems);
effect('clearAllSessionStorage', () => cy.clearAllSessionStorage(), () => (items(), cy.clearAllSessionStorage()), withItems);
const signIn = (test, name) => cy.session([test, name], () => {
  cy.request('POST', at('sign-in', test, `&name=${name}`));
  open(test);
  cy.window().then((win) => win.localStorage.setItem('who', name));
});
// The third time it is there already, so nobody signs in again.
effect('session', (test) => signIn(test, 'ada'), (test) => (open(test), signIn(test, 'alan'), open(test), signIn(test, 'ada')), thenOpened());

effect('request', (test) => cy.request(at('asked', test)), (test) => cy.request({ method: 'POST', url: at('asked', test), body: { a: [1] }, headers: { 'x-given': 'yes' }, auth: { user: 'u', pass: 'p' } }), {});
const ask = (test) => (cy.window().then((win) => win.ask(`/effect/asked?for=${test}`, { method: 'POST', body: 'plain' })), cy.wait(100));
effect(
  'intercept',
  (test) => (cy.intercept('/effect/asked*', { statusCode: 201, body: 'made up' }), ask(test)),
  (test) => (cy.intercept('/effect/asked*', (request) => { request.headers['x-given'] = 'added'; request.body = 'changed'; request.reply((response) => { response.body = 'also changed'; }); }), ask(test)),
  onPage,
);
effect('wait', (test) => (cy.wait(400), cy.request(at('later', test))), (test) => (cy.wait(400), cy.request(at('later', test))), { before: (test) => cy.request(at('later', test, '&first')) });

effect('clock', () => cy.clock(1000), () => (cy.clock().then((clock) => clock.restore()), cy.clock(5000)), thenOpened());
effect('tick', () => cy.tick(1000), () => cy.tick(2500), { before: (test) => (cy.clock(0), open(test, '&ticks')) });

effect('task', (test) => cy.task('leave', { test, value: 1 }), (test) => cy.task('leave', { test, value: { two: [2] } }));
effect('exec', (test) => cy.exec(`node leave.js ${test} 1`), (test) => cy.exec(`node leave.js ${test} "$GIVEN"`, { env: { GIVEN: 'two words' } }), { until: 15 });
effect('writeFile', (test) => cy.writeFile(`cypress/written/${test}.json`, { a: 1 }), (test) => cy.writeFile(`cypress/written/${test}.json`, '\nmore', { flag: 'a+' }));
effect('screenshot', (test) => cy.get('#shape').screenshot(test), (test) => cy.get('#shape').screenshot(test, { padding: 10 }), onPage);

// The application asks its own shop and says what it was told, how often it asked, and whether its real function ran.
const SHOP = `<button id="sell">Sell</button><button id="wonder">Ask</button><script>
  var sales = 0;
  var shop = { price: (count) => { reach('real price', count); return count * 2; } };
  sell.onclick = () => { sales++; reach('sold for', shop.price(sales)); };
  wonder.onclick = () => reach('allowed', confirm('Sell it?'));
</script>`;
const inShop = {
  before: (test) => cy.visit(at('page', test, `&body=${encodeURIComponent(SHOP)}`)),
  after: () => cy.get('@double').then((double) => cy.window().then((win) => {
    expect(double.callCount, 'calls the application counted').to.equal(win.sales);
    win.reach('counted', double.callCount, double.args.map(([first]) => first));
  })),
};
const sell = () => cy.get('#sell').click();
effect(
  'stub',
  () => (cy.window().then((win) => { cy.stub(win.shop, 'price').returns(5).as('double'); }), sell(), sell()),
  () => (cy.window().then((win) => { cy.stub(win, 'confirm').returns(false).as('question'); }), cy.get('#wonder').click(), cy.get('@question').should('have.been.calledOnceWith', 'Sell it?')),
  inShop,
);
effect(
  'spy',
  () => (cy.window().then((win) => { cy.spy(win.shop, 'price').as('double'); }), sell(), sell()),
  () => (cy.window().then((win) => { cy.spy(win, 'confirm').as('question'); }), cy.get('#wonder').click(), cy.get('@question').then((question) => cy.window().then((win) => { win.reach('asked', question.callCount); }))),
  inShop,
);
