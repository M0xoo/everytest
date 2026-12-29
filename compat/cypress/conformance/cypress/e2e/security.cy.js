// A page's own security rules: what they still stop when a test runs next to the page. The application writes down what got
// through (witness.mjs), so a rule that one tool lifts and the other does not is a difference even if both tests pass.
const OTHER = 'http://127.0.0.1:4601';
const image = (test, from) => `new Image().src = '/effect/asked?for=${test}&from=${from}'`;
const INLINE = (test) => `<script>${image(test, 'inline')}</script>`;

const rule = (title, steps) =>
  it(title, () => {
    const test = title.replaceAll(' ', '-');
    const address = ({ headers = [], head = '', body = '', at = '' } = {}) =>
      `${at}/effect/page?for=${test}${headers.map((one) => `&header=${encodeURIComponent(one)}`).join('')}&head=${encodeURIComponent(head)}&body=${encodeURIComponent(body)}`;
    steps(test, address);
    cy.wait(200);
  });

describe('content security policy', () => {
  rule('header against inline scripts', (test, address) => cy.visit(address({ headers: ["content-security-policy: script-src 'self'"], body: INLINE(test) })));
  rule('header against connections', (test, address) => {
    cy.visit(address({ headers: ["content-security-policy: connect-src 'none'"] }));
    cy.window().then((win) => win.ask(`/effect/asked?for=${test}`));
  });
  rule('header against eval', (test, address) => {
    cy.visit(address({ headers: ["content-security-policy: script-src 'unsafe-inline'"] }));
    cy.window().then((win) => { win.reach(win.eval('1 + 1')); });
  });
  rule('header that only reports', (test, address) => cy.visit(address({ headers: [`content-security-policy-report-only: script-src 'self'; report-uri /effect/asked?for=${test}&from=report`], body: INLINE(test) })));
  rule('header with a sandbox', (test, address) => cy.visit(address({ headers: ['content-security-policy: sandbox allow-scripts'], body: INLINE(test) })));
  rule('header that wants trusted types', (test, address) => {
    cy.visit(address({ headers: ["content-security-policy: require-trusted-types-for 'script'"], body: '<p id="p"></p>' }));
    cy.get('#p').invoke('html', '<b id="b">x</b>').find('#b').click();
  });
  rule('meta against inline scripts', (test, address) =>
    cy.visit(address({ head: `<meta http-equiv="content-security-policy" content="script-src 'self'">`, body: `${INLINE(test)}<script src="/effect/script.js?for=${test}"></script>` })));
  rule('meta against connections', (test, address) => {
    cy.visit(address({ head: `<meta http-equiv="content-security-policy" content="connect-src 'none'; script-src 'unsafe-inline'">`, body: INLINE(test) }));
    cy.window().then((win) => { win.fetch(`/effect/asked?for=${test}&from=fetch`).catch(() => { win.document.title = 'stopped'; }); });
    cy.title().should('eq', 'stopped');
  });
  rule('meta and actions', (test, address) => {
    cy.visit(address({ head: `<meta http-equiv="content-security-policy" content="script-src 'self'">`, body: `<form action="/effect/sent"><input type="hidden" name="for" value="${test}"><input id="i" name="i"><button id="b">Send</button></form>` }));
    cy.get('#i').type('typed');
    cy.get('#b').click();
    cy.location('pathname').should('eq', '/effect/sent');
  });
  rule('script with a hash that does not fit', (test, address) =>
    cy.visit(address({ body: `<script src="/effect/script.js?for=${test}" integrity="sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="></script>` })));
});

describe('frames', () => {
  rule('page that refuses frames', (test, address) => cy.visit(address({ headers: ['x-frame-options: DENY', "content-security-policy: frame-ancestors 'none'"], body: INLINE(test) })));
  rule('page that breaks out', (test, address) => cy.visit(address({ body: `<script>if (top !== self) { top.location = self.location; } else { ${image(test, 'top')} }</script>` })));
  rule('page that hides in a frame', (test, address) => cy.visit(address({ body: `<style>body { display: none }</style><script>if (self === top) document.querySelector('style').remove(); else { ${image(test, 'framed')} }</script>` })));
  rule('page that asks who is around it', (test, address) => {
    cy.visit(address());
    cy.window().then((win) => { win.eval('reach(self === top, parent === self, window.frameElement === null, location.ancestorOrigins.length)'); });
  });
  rule('frame of the same origin that refuses', (test, address) => cy.visit(address({ body: `<iframe src="${address({ headers: ['x-frame-options: DENY'], body: INLINE(test) }).replaceAll('"', '&quot;')}"></iframe>` })));
  rule('frame of another origin', (test, address) => {
    cy.visit(address({ body: `<iframe id="f" src="${address({ at: OTHER, body: INLINE(test) }).replaceAll('"', '&quot;')}"></iframe>` }));
    cy.get('#f').then(([frame]) => { frame.ownerDocument.defaultView.reach(frame.contentDocument === null); });
  });
  rule('frame that may do nothing', (test, address) => cy.visit(address({ body: `<iframe sandbox src="${address({ body: INLINE(test) }).replaceAll('"', '&quot;')}"></iframe>` })));
  rule('page that stands alone', (test, address) => cy.visit(address({ headers: ['cross-origin-opener-policy: same-origin', 'cross-origin-embedder-policy: require-corp'], body: INLINE(test) })));
});

describe('other origins', () => {
  rule('request that is not allowed', (test, address) => {
    cy.visit(address());
    cy.window().then((win) => win.ask(`${OTHER}/effect/asked?for=${test}`));
  });
  rule('visit that is sent on', (test, address) => cy.visit(`/effect/moved?for=${test}&to=${encodeURIComponent(address({ at: OTHER, body: INLINE(test) }))}`));
  rule('link to another origin', (test, address) => {
    cy.visit(address({ body: `<a id="a" href="${address({ at: OTHER, body: INLINE(test) }).replaceAll('"', '&quot;')}">there</a>` }));
    cy.get('#a').click();
  });
  rule('there and back with origin', (test, address) => {
    cy.visit(address());
    cy.origin(OTHER, { args: { to: address({ at: OTHER, body: '<button id="b">x</button>' }) } }, ({ to }) => {
      cy.visit(to);
      cy.get('#b').click();
    });
    cy.visit(address({ body: '<button id="c">x</button>' }));
    cy.get('#c').click();
  });
  rule('new window', (test, address) => {
    cy.visit(address({ body: `<a id="a" target="_blank" href="${address({ body: INLINE(test) }).replaceAll('"', '&quot;')}">new</a>` }));
    cy.get('#a').invoke('removeAttr', 'target').click();
  });
});

describe('cookies', () => {
  const COOKIES = ['plain=1; Path=/', 'hidden=1; Path=/; HttpOnly', 'strict=1; Path=/; SameSite=Strict', 'lax=1; Path=/; SameSite=Lax', 'none=1; Path=/; SameSite=None; Secure', 'elsewhere=1; Path=/other', 'gone=1; Path=/; Max-Age=0', 'foreign=1; Path=/; Domain=example.com'];
  rule('kinds of cookies', (test, address) => {
    cy.visit(address({ headers: COOKIES.map((one) => `set-cookie: ${one}`) }));
    cy.window().then((win) => win.ask(`/effect/asked?for=${test}`));
    cy.visit(address());
  });
  rule('cookies from a request', (test, address) => {
    cy.request(address({ headers: COOKIES.map((one) => `set-cookie: ${one}`) }));
    cy.visit(address());
  });
  rule('cookies in a frame of another origin', (test, address) => cy.visit(address({ headers: ['set-cookie: here=1; Path=/'], body: `<iframe src="${address({ at: OTHER, headers: COOKIES.map((one) => `set-cookie: ${one}`) }).replaceAll('"', '&quot;')}"></iframe>` })));
});
