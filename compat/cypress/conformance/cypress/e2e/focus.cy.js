// The events of the focus, when the browser window has it and when it does not: both are provoked here.

const PAGE = `<input id="i"><input id="j"><button id="b">b</button><select id="s"><option>1</option></select><input id="hidden" style="display:none"><button id="off" disabled>off</button>
  <svg><a id="a" tabindex="0"><text y="20">a</text></a></svg><script>
  log = [];
  for (const type of ['focus', 'focusin', 'blur', 'focusout', 'change']) window.addEventListener(type, (event) => {
    if (event.target === window) return;
    log.push([type, event.target.id, event.isTrusted, event.bubbles, event.cancelable, event.composed, event instanceof FocusEvent, event.relatedTarget?.id, event.view === window, document.activeElement.id].join(' '));
  }, true);
</script>`;
const said = (name) => cy.window().then((win) => { note(name, win.log.splice(0)); });

/** Opens a tab in front of this one. */
const goBehind = async () => {
  const { targetInfo } = await toBrowser('Target.getTargetInfo');
  const { targetId } = await toBrowser('Target.createTarget', { url: 'about:blank', browserContextId: targetInfo.browserContextId });
  return targetId;
};
const until = async (holds) => {
  for (const start = Date.now(); !holds() && Date.now() - start < 3000; ) await new Promise((resolve) => setTimeout(resolve, 20));
};

const STATES = {
  'in a window that has the focus': { isBehind: false, isKept: true },
  'behind another tab, with the focus kept': { isBehind: true, isKept: true },
  'in a window that has lost the focus': { isBehind: true, isKept: false },
};
for (const [state, { isBehind, isKept }] of Object.entries(STATES)) {
  describe(state, () => {
    let other;
    beforeEach(() => {
      show(PAGE);
      cy.then({ timeout: 10000 }, async () => {
        if (isBehind) other = await goBehind();
        await toBrowser('Emulation.setFocusEmulationEnabled', { enabled: isKept });
        await until(() => top.document.hasFocus() === isKept);
        expect(top.document.hasFocus(), 'the window has the focus').to.equal(isKept);
      });
    });
    afterEach(() => {
      cy.then({ timeout: 10000 }, async () => {
        if (other) await toBrowser('Target.closeTarget', { targetId: other });
        other = undefined;
        await toBrowser('Emulation.setFocusEmulationEnabled', { enabled: true });
        await toBrowser('Page.bringToFront');
      });
    });

    it('commands move it', () => {
      cy.get('#i').focus();
      said('focus');
      cy.get('#i').focus();
      said('focus again');
      cy.get('#j').type('x');
      said('type');
      cy.get('#j').clear();
      said('clear');
      cy.get('#b').click();
      said('click');
      cy.get('#s').select('1');
      said('select');
      cy.get('#s').blur();
      said('blur');
      cy.focused().should('not.exist');
    });

    it('the page moves it', () => {
      const moves = {
        focus: (win) => win.i.focus(),
        'to another': (win) => win.j.focus(),
        'to the same': (win) => win.j.focus(),
        'to a link in a picture': (win) => win.a.focus(),
        'away from what does not have it': (win) => win.i.blur(),
        'to what is hidden': (win) => win.hidden.focus(),
        'to what is disabled': (win) => win.off.focus(),
        'to the first': (win) => win.i.focus({ preventScroll: true }),
        away: (win) => win.i.blur(),
      };
      for (const [name, move] of Object.entries(moves)) {
        cy.window().then((win) => { move(win); });
        said(name);
      }
      cy.document().then((doc) => note('asked', doc.hasFocus()));
    });
  });
}
