// The queries by role, text and label that came with Cypress 16.
const major = Number(Cypress.version.split('.')[0]);

/** Puts this into the page; the larger ones are too long for an address. */
const put = (body) => {
  show('<p>Empty</p>');
  cy.document().then((document) => { document.body.innerHTML = body; });
};
const ids = ($found) => $found.toArray().map((element) => element.id || element.tagName);
/** Notes everything that a query finds, also if that is nothing. */
const found = (name, chain) => chain.should('have.length.gte', 0).then(($found) => note(name, ids($found)));
/** Lets everything through, and keeps what was asked about it. */
const listener = () => {
  const heard = new Map();
  const listen = (text, element) => (heard.set(element, text), true);
  return [listen, () => [...heard].map(([element, text]) => [element?.id || element?.tagName, text])];
};

(major < 16 ? describe.skip : describe)('getBy', () => {
  describe('roles', () => {
    const page = `
      <header id="header">Top</header><nav id="nav"><a id="a-href" href="#x">Link</a><a id="a">No link</a></nav>
      <main id="main"><header id="header-in-main">In</header><footer id="footer-in-main">In</footer>
        <article id="article"><header id="header-in-article">In</header></article><aside id="aside">Aside</aside>
        <section id="section">Plain</section><section id="section-named" aria-label="Named">Named</section><section id="section-titled" title="Titled">T</section>
        <form id="form"><input id="input-plain"></form><form id="form-named" aria-label="Named"></form><form id="form-name" name="Named"></form></main>
      <search id="search">Search</search><address id="address">Street</address><hgroup id="hgroup"><h1 id="h1">One</h1></hgroup>
      <h2 id="h2">Two</h2><h6 id="h6">Six</h6><div id="heading-div" role="heading" aria-level="3">Three</div>
      <button id="button">Press</button><div id="button-div" role="button">Div</div><button id="button-tab" role="tab">Tab</button><button id="button-popup" aria-haspopup="true">Menu</button><button id="button-pressed" aria-pressed="true">On</button>
      <input id="text" type="text"><input id="text-none"><input id="text-list" list="list"><input id="text-combo" role="combobox"><input id="text-unknown" type="nonsense">
      <input id="email" type="email"><input id="email-list" type="email" list="list"><input id="tel" type="tel"><input id="url" type="url"><input id="search-input" type="search"><input id="search-list" type="search" list="list"><input id="password" type="password">
      <input id="number" type="number"><input id="range" type="range"><input id="date" type="date"><input id="time" type="time"><input id="color" type="color"><input id="file" type="file"><input id="hidden-input" type="hidden">
      <input id="checkbox" type="checkbox"><input id="checkbox-switch" type="checkbox" role="switch"><input id="checkbox-pressed" type="checkbox" aria-pressed="true"><input id="radio" type="radio">
      <input id="submit" type="submit"><input id="reset" type="reset"><input id="input-button" type="button" value="B"><input id="image" type="image" alt="I">
      <datalist id="list"><option id="datalist-option">D</option></datalist><textarea id="textarea"></textarea>
      <select id="select"><optgroup id="optgroup" label="G"><option id="option">O</option></optgroup></select><select id="select-multiple" multiple><option id="option-multiple">M</option></select><select id="select-size" size="3"></select><select id="select-size-1" size="1"></select>
      <ul id="ul"><li id="li">I</li></ul><ol id="ol"><li id="li-ol">I</li></ol><menu id="menu-tag"><li id="li-menu">I</li></menu><li id="li-alone">I</li>
      <dl id="dl"><dt id="dt">T</dt><dd id="dd">D</dd></dl><dfn id="dfn">D</dfn>
      <table id="table"><caption id="caption">C</caption><thead id="thead"><tr id="tr"><th id="th">H</th><th id="th-col" scope="col">H</th></tr></thead><tbody id="tbody"><tr id="tr-body"><th id="th-row" scope="row">R</th><td id="td">D</td></tr></tbody><tfoot id="tfoot"></tfoot></table>
      <table id="grid-table" role="grid"><tr id="tr-grid"><td id="td-grid">D</td></tr></table>
      <img id="img" src="data:," alt="Alt"><img id="img-empty" src="data:," alt=""><img id="img-none" src="data:,"><svg id="svg"></svg><svg id="svg-img" role="img"></svg><figure id="figure"><figcaption id="figcaption">F</figcaption></figure>
      <picture id="picture"></picture><canvas id="canvas"></canvas><video id="video"></video><audio id="audio"></audio><iframe id="iframe"></iframe><object id="object"></object><embed id="embed"><map id="map" name="m"><area id="area" href="#"><area id="area-none"></map><math id="math"></math>
      <p id="p">P</p><hr id="hr"><blockquote id="blockquote">B</blockquote><pre id="pre">P</pre><div id="div">D</div><span id="span">S</span>
      <b id="b">b</b><i id="i">i</i><u id="u">u</u><s id="s">s</s><small id="small">s</small><strong id="strong">s</strong><em id="em">e</em><code id="code">c</code><del id="del">d</del><ins id="ins">i</ins><mark id="mark">m</mark><sub id="sub">s</sub><sup id="sup">s</sup><time id="time-tag">t</time><kbd id="kbd">k</kbd><samp id="samp">s</samp><var id="var">v</var><q id="q">q</q><abbr id="abbr" title="A">a</abbr><cite id="cite">c</cite><data id="data" value="1">d</data><bdi id="bdi">b</bdi><bdo id="bdo" dir="ltr">b</bdo><ruby id="ruby">r<rt id="rt">t</rt></ruby>
      <progress id="progress"></progress><meter id="meter"></meter><output id="output">O</output><label id="label">L</label><fieldset id="fieldset"><legend id="legend">L</legend></fieldset>
      <details id="details" open><summary id="summary">S</summary></details><dialog id="dialog" open>D</dialog><dialog id="dialog-closed">D</dialog><div id="dialog-div" role="dialog">D</div>
      <div id="two" role="nonsense button">Two</div><div id="two-known" role="tab button">Two</div><div id="upper" role="BUTTON">Upper</div><div id="spaces" role="  button  ">Spaces</div><div id="empty" role="">Empty</div>
      <ul id="presentation" role="presentation"><li id="li-presentation">I</li></ul><ul id="none" role="none"><li id="li-none">I</li></ul><button id="button-none" role="none">N</button>
      <div id="menu" role="menu"><div id="menuitem" role="menuitem">I</div></div><div id="alert" role="alert">A</div><div id="status" role="status">S</div><div id="tab" role="tab">T</div><div id="tree" role="tree"></div><div id="tooltip" role="tooltip">T</div><div id="nonsense" role="nonsense">N</div><div id="editable" contenteditable="true">E</div><div id="chapter" role="doc-chapter">C</div>
      <my-button id="custom">C</my-button><my-button id="custom-role" role="button">C</my-button>
      <div aria-hidden="true"><button id="hidden-aria">H</button></div><button id="hidden-display" style="display: none">H</button><button id="hidden-visibility" style="visibility: hidden">H</button><button id="hidden-opacity" style="opacity: 0">H</button><button id="hidden-attribute" hidden>H</button><button id="hidden-false" aria-hidden="false">H</button><div inert><button id="hidden-inert">H</button></div><div style="visibility: hidden"><button id="shown-inside" style="visibility: visible">H</button></div><button id="hidden-size" style="width: 0; height: 0; overflow: hidden; padding: 0; border: 0">H</button><details id="details-closed"><summary id="summary-closed">S</summary><button id="hidden-details">H</button></details>
      <footer id="footer">Bottom</footer>`;
    const roles = `alert alertdialog application article banner blockquote button caption cell checkbox code columnheader combobox comment complementary contentinfo definition deletion dialog directory document emphasis feed figure form generic graphics-document grid gridcell group heading image img insertion label legend link list listbox listitem log main mark marquee math menu menubar menuitem menuitemcheckbox menuitemradio meter navigation none note option paragraph presentation progressbar radio radiogroup region row rowgroup rowheader scrollbar search searchbox sectionfooter sectionheader separator slider spinbutton status strong subscript suggestion superscript switch tab table tablist tabpanel term text textbox time timer toolbar tooltip tree treegrid treeitem doc-chapter command composite input landmark range roletype section sectionhead select structure widget window iframe video Iframe audio canvas DescriptionList nonsense BUTTON`.split(' ');
    for (const role of roles) {
      it(role, () => {
        put(page);
        found('as it is', cy.getByRole(role, { timeout: 100 }));
        found('with a role attribute', cy.getByRole(role, { native: false, timeout: 100 }));
        found('with the hidden ones', cy.getByRole(role, { hidden: true, native: false, timeout: 100 }));
      });
      it(`${role}, native`, () => {
        put(page);
        found('native', cy.getByRole(role, { native: true, timeout: 100 }));
      });
    }
  });

  describe('names', () => {
    const named = (title, role, html, options) => it(title, () => {
      const [name, heard] = listener();
      put(html);
      cy.getByRole(role, { name, hidden: true, native: false, ...options }).should('have.length.gte', 1).then(() => note('names', heard()));
    });
    named('of buttons', 'button', `
      <button id="text">Save</button><button id="space">  Save \n  <b>the</b>   draft </button><button id="nbsp">a&nbsp;b</button><button id="blocks"><div>One</div><div>Two</div></button><button id="inline"><span>One</span><span>Two</span></button><button id="br">One<br>Two</button>
      <button id="label" aria-label=" Close  it ">X</button><button id="label-empty" aria-label="">X</button><button id="label-space" aria-label="  ">X</button><button id="title" title="Title"></button><button id="title-text" title="Title">Text</button>
      <span id="l1">First</span><span id="l2" hidden>Second <i style="display: none">deep</i></span><button id="labelled" aria-labelledby="l1 l2" aria-label="No">X</button><button id="labelled-nobody" aria-labelledby="nobody">X</button><button id="labelled-self" aria-label="Delete" aria-labelledby="labelled-self l1">X</button>
      <button id="image"><img src="data:," alt="Picture"> text</button><button id="image-only"><img src="data:," alt="Picture"></button><button id="svg"><svg><title>Drawing</title></svg></button><button id="svg-label"><svg aria-label="Drawing"></svg></button>
      <button id="hidden-part">Seen<span style="display: none">Not</span><span aria-hidden="true">Nor</span><span style="visibility: hidden">Nor this</span></button><button id="css" class="css">Text</button><style>.css::before { content: "Before "; } .css::after { content: " after"; } .upper { text-transform: uppercase; }</style><button id="upper" class="upper">upper</button>
      <button id="nested-label"><span aria-label="Inner">X</span> out</button><button id="nested-title"><span title="Inner"></span></button><button id="input-inside">Before <input value="value"> after</button><button id="empty"></button><div id="div" role="button">Div <span>in</span></div>
      <label for="with-label">From a label</label><button id="with-label">Own</button><label>Around <button id="around">Own</button></label><button id="value" value="Value"></button><button id="script"><script>1</script>Script<style>a{}</style></button>
      <input id="submit" type="submit"><input id="submit-value" type="submit" value="Go"><input id="submit-empty" type="submit" value=""><input id="reset" type="reset"><input id="input-button" type="button"><input id="input-image" type="image"><input id="input-image-alt" type="image" alt="Alt"><input id="input-image-value" type="image" value="Value"><input id="input-title" type="button" title="Title">
      <button id="slot">a<span>b</span>c <span>d</span></button><button id="zero">a\u200bb\u00adc</button>`);
    named('of fields', 'textbox', `
      <label for="for">For</label><input id="for"><label>Around <input id="around" value="value"></label><label>Two <input id="first"><input id="second"></label><label for="several">One</label><label for="several">Another</label><input id="several">
      <input id="placeholder" placeholder="Place"><input id="title" title="Title"><input id="both" placeholder="Place" title="Title"><input id="aria-placeholder" aria-placeholder="Place"><input id="label" aria-label="Aria"><label for="label">Label</label><input id="nothing" value="value" name="name">
      <label>Before <b>bold</b> <select><option>Chosen</option><option>Other</option></select> <input id="with-select"> after</label><label for="area">Area</label><textarea id="area">text</textarea><label for="hidden-label" style="display: none">Hidden</label><input id="hidden-label"><label>Required<span aria-hidden="true">*</span> <input id="star"></label>
      <div id="editable" role="textbox" contenteditable>Words</div><p id="d">Described</p><input id="described" aria-describedby="d"><fieldset><legend>Legend</legend><input id="in-fieldset"></fieldset><span id="v">Ref <input value="inner"> end</span><input id="ref" aria-labelledby="v">`);
    named('of checkboxes', 'checkbox', `<label><input id="a" type="checkbox"> Agree</label><label><input id="b" type="checkbox"> Every <input value="5"> minutes</label><label><input id="c" type="checkbox"> Every <select><option>five</option><option selected>ten</option></select> minutes</label><label><input id="d" type="checkbox"> At <input type="range" value="7" aria-valuetext="seven"></label><div id="e" role="checkbox">Div</div><input id="f" type="checkbox" value="v" title="T">`);
    named('of links', 'link', `<a id="a" href="#">Text</a><a id="b" href="#"><img src="data:," alt="Alt"></a><a id="c" href="#" title="Title"></a><a id="d" href="#"><h2>Head</h2><p>Words</p></a><a id="e" href="#"></a><a id="f" href="#" title="More">Text</a><map name="m"><area id="g" href="#" alt="Area"></map>`);
    named('of images', 'img', `<img id="a" src="data:," alt="Alt"><img id="b" src="data:," title="Title"><img id="c" src="data:,"><svg id="d" role="img"><title>Drawing</title></svg><svg id="e" role="img" aria-label="Aria"></svg><div id="f" role="img">Text</div><img id="g" src="data:," alt=" a  b ">`);
    named('of headings', 'heading', `<h1 id="a">One <small>small</small></h1><h2 id="b"><a href="#">Link</a></h2><h3 id="c" aria-label="Aria">X</h3><h4 id="d"></h4><h5 id="e">a<br>b</h5><h6 id="f"><span>a</span><div>b</div></h6>`);
    named('of tables', 'table', '<table id="a"><caption>Caption</caption><tr><td>1</td></tr></table><table id="b" summary="Summary"></table><table id="c" title="Title"><tr><td>1</td></tr></table><table id="d"><tr><td>1</td></tr></table>');
    named('of rows', 'row', '<table><tr id="a"><td>1</td><td>2</td></tr><tr id="b"><th>H</th><td><input value="v"></td></tr><tr id="c" aria-label="Row"><td>1</td></tr></table>');
    named('of cells', 'cell', '<table><tr><td id="a">1</td><td id="b"><b>2</b><i>3</i></td><td id="c" title="T"></td></tr></table>');
    named('of groups', 'group', '<fieldset id="a"><legend>Legend</legend></fieldset><fieldset id="b"></fieldset><fieldset id="c" aria-label="Aria"><legend>Legend</legend></fieldset><div id="d" role="group">Text</div><details id="e"><summary>Sum</summary></details><optgroup id="f" label="L"></optgroup>');
    named('of lists', 'list', '<ul id="a"><li>I</li></ul><ul id="b" aria-label="Aria"></ul><ul id="c" title="Title"></ul>');
    named('of entries', 'listitem', '<ul><li id="a">I</li><li id="b" aria-label="Aria">X</li></ul>');
    named('of choices', 'option', '<select><option id="a">One</option><option id="b" label="Label">Two</option><option id="c" value="v"></option></select><div id="d" role="option">Div</div>');
    named('of lists to choose from', 'combobox', '<label for="a">Label</label><select id="a"><option>One</option></select><select id="b"><option>One</option></select><select id="c" title="T"></select><input id="d" role="combobox" value="v" placeholder="P">');
    named('of regions', 'region', '<section id="a" aria-label="Aria">X</section><section id="b" aria-labelledby="h"><h2 id="h">Head</h2></section><section id="c" title="Title">X</section><div id="d" role="region">Text</div>');
    named('of dialogs', 'dialog', '<dialog id="a" open>Text</dialog><dialog id="b" open aria-labelledby="t"><h2 id="t">Head</h2></dialog><div id="c" role="dialog" aria-label="Aria"></div>');
    named('of figures', 'figure', '<figure id="a"><img src="data:," alt="Alt"><figcaption>Caption</figcaption></figure><figure id="b">Text</figure>');
    named('of tabs', 'tab', '<div id="a" role="tab">One</div><button id="b" role="tab" title="T">Two <span>3</span></button>');
    named('of paragraphs', 'paragraph', '<p id="a">Text</p><p id="b" aria-label="Aria">Text</p><p id="c" title="T">Text</p>');
    named('of what has no role to speak of', 'generic', '<div id="a">Text</div><span id="b" aria-label="Aria">Text</span>');
    named('of progress', 'progressbar', '<label>Label <progress id="a" value="1" max="2">half</progress></label><progress id="b" title="T"></progress><div id="c" role="progressbar" aria-valuetext="v">Text</div>');

    it('as a string, a number, a pattern', () => {
      put('<button id="a">Save</button><button id="b">save</button><button id="c">Save draft</button><button id="d">7</button><button id="e">17</button><button id="f"></button><button id="g">  Save  </button>');
      for (const name of ['Save', 'save', 'Sav', ' Save ', 7, '7', '', /save/i, /^Save$/, /7/, /save/gi, /^$/]) found(String(name), cy.getByRole('button', { name, timeout: 100 }));
      found('undefined', cy.getByRole('button', { name: undefined, timeout: 100 }));
      found('false', cy.getByRole('button', { name: () => false, timeout: 100 }));
      found('something', cy.getByRole('button', { name: () => 'yes', timeout: 100 }));
    });
    it('with a pattern that remembers', () => {
      const name = /save/g;
      put('<button id="a">save</button><button id="b">save</button><button id="c">save</button>');
      found('first', cy.getByRole('button', { name }));
      found('second', cy.getByRole('button', { name }));
      cy.then(() => note('last index', name.lastIndex));
    });
  });

  describe('text', () => {
    const page = `<h1 id="h">Order placed</h1><button id="split">Save <b id="bold">draft</b></button><p id="between">one <i id="i">two</i> three</p><p id="space">  a \n  b&nbsp;c </p><p id="parts"></p>
      <input id="submit" type="submit" value="Send"><input id="reset" type="reset" value="Send"><input id="button" type="button" value="Send"><input id="text" value="Send"><input id="image" type="image" value="Send" alt="Send"><input id="submit-none" type="submit">
      <script id="script">Send</script><style id="style">Send</style><noscript id="noscript">Send</noscript><template id="template"><p>Send</p></template><textarea id="textarea">Send</textarea><select id="select"><option id="option">Send</option></select>
      <p id="hidden" style="display: none">Send</p><p id="aria" aria-hidden="true">Send</p><p id="upper" style="text-transform: uppercase">Send</p><p id="label" aria-label="Send">X</p><p id="comment">Se<!-- -->nd</p><div id="outer"><div id="inner">Send</div></div><p id="empty"></p><p id="br">a<br>b</p><svg><text id="svg">Send</text></svg><p id="number">42</p><p id="zero">0</p><p id="soft">so\u00adft</p>`;
    beforeEach(() => put(page));
    it('of every element', () => {
      const [listen, heard] = listener();
      cy.getByText(listen).should('have.length.gte', 1).then(($found) => note('texts', [heard(), ids($found)]));
    });
    it('whole', () => {
      for (const text of ['Order placed', 'order placed', 'Order', 'Save', 'Save draft', 'one three', 'one  three', 'a b c', ' a b c ', 'a b\u00a0c', 'Send', 'ab', 'a b', 42, 0, '42', 'so\u00adft', 'soft', /send/i, /^one/, /^$/, /o/g]) found(String(text), cy.getByText(text, { timeout: 100 }));
    });
    it('in part', () => {
      for (const text of ['order', 'PLACED', 'sav', 'save draft', 'one  three', 'send', 4, '']) found(String(text), cy.getByText(text, { exact: false, timeout: 100 }));
      found('a pattern', cy.getByText(/order/, { exact: false, timeout: 100 }));
      found('exact: undefined', cy.getByText('order', { exact: undefined, timeout: 100 }));
      found('exact: null', cy.getByText('order', { exact: null, timeout: 100 }));
    });
    it('below an element', () => {
      found('of its own', cy.get('#h').getByText('Order placed', { timeout: 100 }));
      found('below', cy.get('#outer').getByText('Send'));
      found('of several', cy.get('#outer, #inner, #split').getByText(/./));
      found('of the document', cy.document().getByText('Order placed', { timeout: 100 }));
      cy.get('#outer').within(() => {
        found('within', cy.getByText('Send'));
        found('within, chained', cy.get('#inner').getByText('Send', { timeout: 100 }));
        found('within, root', cy.root().getByText('Send'));
      });
      found('of the body', cy.get('body').getByText('42'));
      found('chained twice', cy.get('body').getByText('one three').getByText('two'));
    });
    it('in the head', () => {
      cy.document().then((document) => { document.title = 'The title'; });
      found('title', cy.getByText('The title', { timeout: 100 }));
      found('title from the page', cy.get('html').getByText('The title', { timeout: 100 }));
    });
    it('of a value', () => {
      cy.wrap('a string').getByText('Send', { timeout: 100 }).then(($found) => note('a string', ids($found)));
    });
    it('of nothing', () => {
      cy.wrap(null).getByText('Order placed', { timeout: 100 }).then(($found) => note('null', ids($found)));
    });
    it('of an element that is gone', () => {
      cy.get('#outer').then(($outer) => { $outer.remove(); return $outer; }).getByText('Send', { timeout: 100 }).then(($found) => note('gone', ids($found)));
    });
    it('that comes later', () => {
      cy.document().then((document) => setTimeout(() => { document.querySelector('#parts').textContent = 'Late'; }, 200));
      cy.getByText('Late').should('have.id', 'parts').and('be.visible').then(which);
      cy.getByText('Never').should('not.exist').then((value) => note('not there', value));
      function which($found) { note('late', [ids($found), $found.selector ?? null]); }
    });
    it('that goes away', () => {
      cy.document().then((document) => setTimeout(() => document.querySelector('#h').remove(), 200));
      cy.getByText('Order placed').should('not.exist');
      cy.get('#h').should('not.exist');
    });
    it('with an alias, and a click', () => {
      cy.document().then((document) => { document.querySelector('#inner').onclick = () => { document.querySelector('#parts').textContent = 'clicked'; }; });
      cy.get('#outer').getByText('Send').as('send').click();
      cy.get('#parts').should('have.text', 'clicked');
      cy.get('@send').then(($found) => note('alias', ids($found)));
    });
  });

  describe('labels', () => {
    const page = `<label id="l1" for="for">For</label><input id="for"><label id="l2">Around <input id="around"></label><label id="l3">Two <input id="first"><input id="second"></label><label id="l4" for="several">One</label><label id="l5" for="several">Another</label><input id="several">
      <label id="l6">Country <select id="select"><option id="option">France</option></select></label><label id="l7">Text <textarea id="area">inside</textarea> after</label><label id="l8">Press <button id="button">me</button></label>
      <input id="aria" aria-label="Aria"><div id="aria-div" aria-label="Aria">X</div><span id="s1">Ref one</span><span id="s2">Ref two</span><input id="labelled" aria-labelledby="s1 s2"><div id="labelled-div" aria-labelledby="s1">X</div><input id="labelled-nobody" aria-labelledby="nobody">
      <input id="mixed" aria-label="Mixed aria" aria-labelledby="s2"><label id="l9" for="mixed">Mixed label</label><label id="l10" for="nobody">Nobody</label><label id="l11">Empty</label><label id="l12" for="div">Div</label><div id="div">X</div><label id="l13" for="hidden-input">Hidden input</label><input id="hidden-input" type="hidden">
      <label id="l14">Hidden first <input id="h1" type="hidden"><input id="h2"></label><label id="l15" for="other">For other <input id="inside-other"></label><input id="other"><label id="l16"> a \n b </label><label id="l17" for="space">  a \n  b&nbsp;c </label><input id="space"><input id="placeholder" placeholder="Place" title="Title">
      <label id="l18" for="hidden" style="display: none">Hidden</label><input id="hidden"><label id="l19" for="split">Sp<b>lit</b> label<span style="display: none">not</span></label><input id="split"><input id="empty" aria-label=""><label id="l20" for="output">Output</label><output id="output"></output><label id="l21" for="progress">Progress</label><progress id="progress"></progress>
      <fieldset id="fieldset"><legend id="legend">Legend</legend><input id="in-fieldset"></fieldset><label id="l22">7 <input id="seven"></label><label id="l23" for="named-twice" aria-label="Label of label">Own</label><input id="named-twice"><my-field id="custom" aria-label="Custom"></my-field><label id="l24" for="custom-for">Custom for</label><my-field id="custom-for"></my-field>`;
    beforeEach(() => put(page));
    it('of every element', () => {
      const heard = [];
      cy.getByLabelText((text, element) => (heard.some(([id, one]) => id === element?.id && one === text) || heard.push([element?.id, text]), true)).then(($found) => note('labels', [heard, ids($found)]));
    });
    it('of every element, if none is right', () => {
      const heard = [];
      found('nothing', cy.getByLabelText((text, element) => (heard.some(([id, one]) => id === element?.id && one === text) || heard.push([element?.id, text]), false), { timeout: 100 }));
      cy.then(() => note('labels', heard));
    });
    it('whole', () => {
      for (const text of ['For', 'for', 'Around', 'Two', 'One', 'Another', 'One Another', 'Another One', 'Country', 'Country France', 'Text after', 'Text', 'Press', 'Press me', 'Aria', 'Ref one', 'Ref two', 'Ref one Ref two', 'Mixed aria', 'Mixed label', 'Nobody', 'Empty', 'Div', 'Hidden input', 'Hidden first', 'For other', 'a b', 'a b c', 'Place', 'Title', 'Hidden', 'Split label', 'Split labelnot', '', 'Output', 'Progress', 'Legend', 7, '7', 'Own', 'Label of label', 'Custom', 'Custom for', /^aria$/i, /one/i, /Ref/]) found(String(text), cy.getByLabelText(text, { timeout: 100 }));
    });
    it('in part', () => {
      for (const text of ['aro', 'REF', 'one', 'e a', 'mixed', '']) found(text, cy.getByLabelText(text, { exact: false, timeout: 100 }));
    });
    it('below an element', () => {
      found('label outside', cy.get('#fieldset').getByLabelText('For', { timeout: 100 }));
      found('of its own', cy.get('#aria').getByLabelText('Aria', { timeout: 100 }));
      found('below a label', cy.get('#l2').getByLabelText('Around'));
      cy.get('#l2').within(() => found('within', cy.getByLabelText('Around')));
      cy.getByLabelText('Around').type('typed').should('have.value', 'typed');
      cy.getByLabelText('Country').select('France').should('have.value', 'France');
    });
  });

  describe('places', () => {
    it('below elements, by role', () => {
      put('<nav id="n"><button id="a">One</button><div id="d"><button id="b">Two</button></div></nav><button id="c">One</button><button id="self">Self <i role="tab" id="t">T</i></button>');
      found('below', cy.get('#n').getByRole('button'));
      found('of several, once each and in order', cy.get('#d, #n').getByRole('button'));
      found('not itself', cy.get('#self').getByRole('button', { timeout: 100 }));
      cy.get('#d').within(() => {
        found('within', cy.getByRole('button'));
        found('out again', cy.document().its('body').getByRole('button'));
      });
      cy.getByRole('button', { name: 'Two' }).should('have.id', 'b').parent().should('have.id', 'd');
      cy.getByRole('button').first().should('have.id', 'a');
      cy.getByRole('button').eq(2).should('have.id', 'c');
      cy.getByRole('button').should('have.length', 4);
      cy.getByRole('navigation').getByRole('button', { name: 'One' }).then(($found) => note('chained', ids($found)));
    });
    it('in shadows', () => {
      put('<div id="host"></div><button id="out">Out</button><label id="l" for="in-label">Cross</label>');
      cy.document().then((document) => {
        document.querySelector('#host').attachShadow({ mode: 'open' }).innerHTML = '<button id="in">In</button><p id="p">Words</p><label>Shadow label <input id="field"></label><input id="in-label"><slot></slot>';
      });
      for (const includeShadowDom of [undefined, true, false]) {
        found(`role ${includeShadowDom}`, cy.getByRole('button', { includeShadowDom, timeout: 100 }));
        found(`text ${includeShadowDom}`, cy.getByText('Words', { includeShadowDom, timeout: 100 }));
        found(`label ${includeShadowDom}`, cy.getByLabelText('Shadow label', { includeShadowDom, timeout: 100 }));
        found(`label across ${includeShadowDom}`, cy.getByLabelText('Cross', { includeShadowDom, timeout: 100 }));
      }
      found('from the host', cy.get('#host').getByRole('button', { includeShadowDom: true, timeout: 100 }));
      found('from the shadow', cy.get('#host').shadow().getByRole('button', { timeout: 100 }));
      found('text from the shadow', cy.get('#host').shadow().getByText('Words', { timeout: 100 }));
      found('label from the shadow', cy.get('#host').shadow().getByLabelText('Shadow label', { timeout: 100 }));
    });
    it('is asked again together with what it hangs on', () => {
      put('<div id="list"></div>');
      cy.document().then((document) => {
        setTimeout(() => { document.querySelector('#list').innerHTML = '<ul><li>One</li></ul>'; }, 100);
        setTimeout(() => { document.querySelector('#list').innerHTML = '<ul><li id="late">Two</li></ul>'; }, 300);
      });
      cy.get('#list').getByRole('listitem').getByText('x', { timeout: 50 }).should('not.exist');
      cy.get('#list').getByRole('listitem', { name: undefined }).should('have.id', 'late').then(($found) => note('late', ids($found)));
    });
    it('is a query that can be overwritten', () => {
      put('<button id="a">One</button>');
      Cypress.Commands.overwriteQuery('getByRole', function (original, role, options) {
        return original.call(this, role === 'knob' ? 'button' : role, options);
      });
      cy.getByRole('knob').then(($found) => note('overwritten', ids($found)));
    });
    it('is in the log as any query', () => {
      const logs = [];
      put('<button id="a">One</button><label>Name <input></label>');
      cy.on('log:added', ({ name, message }) => /^getBy/.test(name) && logs.push([name, message]));
      cy.getByRole('button');
      cy.getByRole('button', { name: 'One' });
      cy.getByRole('button', { name: /one/i, hidden: true, native: false });
      cy.getByRole('button', { name: () => true });
      cy.getByText('One', { exact: false });
      cy.getByText(/One/);
      cy.getByLabelText('Name');
      cy.getByText('One', { log: false });
      cy.then(() => note('logs', logs));
    });
  });

  describe('what goes wrong', () => {
    const wrong = (title, run) => it(title, () => {
      failsWith('');
      put('<button id="a">One</button><div id="d" role="button">Div</div><button style="display: none">Hidden</button><label>Name <input></label><p>Words</p><div id="box"><p>Inside</p></div>');
      run();
    });
    const timeout = 100;
    wrong('role: not there', () => cy.getByRole('tab', { timeout }));
    wrong('role: another name', () => cy.getByRole('button', { name: 'Two', timeout }));
    wrong('role: a pattern', () => cy.getByRole('button', { name: /two/i, timeout }));
    wrong('role: a function', () => cy.getByRole('button', { name: () => false, timeout }));
    wrong('role: only by attribute', () => cy.getByRole('button', { name: 'Div', timeout }));
    wrong('role: only hidden', () => cy.getByRole('button', { name: 'Hidden', timeout }));
    wrong('role: all options', () => cy.getByRole('tab', { name: 'x', hidden: true, native: false, timeout }));
    wrong('role: below an element', () => cy.get('#box').getByRole('button', { timeout }));
    wrong('role: within an element', () => cy.get('#box').within(() => cy.getByRole('button', { timeout })));
    wrong('role: there and should not be', () => cy.getByRole('button', { timeout }).should('not.exist'));
    wrong('role: another length', () => cy.getByRole('button', { timeout }).should('have.length', 3));
    wrong('role: an assertion on nothing', () => cy.getByRole('tab', { timeout }).should('be.visible'));
    wrong('role: the time of the test', () => cy.getByRole('tab'));
    wrong('text: not there', () => cy.getByText('Nowhere', { timeout }));
    wrong('text: in part', () => cy.getByText('nowhere', { exact: false, timeout }));
    wrong('text: a pattern', () => cy.getByText(/nowhere/, { timeout }));
    wrong('text: a function', () => cy.getByText(() => false, { timeout }));
    wrong('text: a number', () => cy.getByText(5, { timeout }));
    wrong('text: below an element', () => cy.get('#box').getByText('Words', { timeout }));
    wrong('text: there and should not be', () => cy.getByText('Words', { timeout }).should('not.exist'));
    wrong('label: not there', () => cy.getByLabelText('Nowhere', { timeout }));
    wrong('label: in part', () => cy.getByLabelText('nowhere', { exact: false, timeout }));
    wrong('label: below an element', () => cy.get('#box').getByLabelText('Name', { timeout }));
    for (const [title, value] of Object.entries({ undefined: undefined, null: null, empty: '', number: 5, object: {}, array: ['button'], pattern: /button/, true: true, NaN })) {
      wrong(`role as ${title}`, () => cy.getByRole(value, { timeout }));
      wrong(`name as ${title}`, () => cy.getByRole('button', { name: value, timeout }));
      wrong(`text as ${title}`, () => cy.getByText(value, { timeout }));
      wrong(`label as ${title}`, () => cy.getByLabelText(value, { timeout }));
      wrong(`options of a role as ${title}`, () => cy.getByRole('button', value));
      wrong(`options of a text as ${title}`, () => cy.getByText('Words', value));
      wrong(`hidden as ${title}`, () => cy.getByRole('button', { hidden: value, timeout }));
      wrong(`native as ${title}`, () => cy.getByRole('button', { native: value, timeout }));
      wrong(`exact as ${title}`, () => cy.getByText('words', { exact: value, timeout }));
    }
    wrong('an option that is none', () => cy.getByRole('button', { level: 2, timeout }));
    wrong('an option of Testing Library', () => cy.getByText('Words', { selector: 'p', timeout }));
    wrong('a name that throws', () => cy.getByRole('button', { name: () => { throw new Error('mine'); }, timeout }));
    wrong('a text that throws', () => cy.getByText(() => { throw new Error('mine'); }, { timeout }));
    wrong('a click on two', () => cy.getByRole('button', { native: false, timeout }).click({ timeout }));
  });

  describe('the finer points', () => {
    const wrong = (title, html, run) => it(title, () => {
      failsWith('');
      put(html);
      run();
    });
    const timeout = 100;
    for (const role of 'article banner blockquote button caption cell checkbox code columnheader combobox complementary contentinfo definition deletion dialog emphasis figure form generic gridcell group heading img insertion link list listbox listitem main mark math meter navigation option paragraph presentation progressbar radio region row rowgroup rowheader searchbox separator slider spinbutton status strong subscript superscript table term textbox time'.split(' ')) {
      wrong(`${role} by attribute only`, `<svg role="${role}" aria-label="It"></svg>`, () => cy.getByRole(role, { timeout }));
    }
    const names = (title, role, html) => it(title, () => {
      const [name, heard] = listener();
      put(html);
      cy.getByRole(role, { name, hidden: true, native: false }).then(() => note('names', heard()));
    });
    names('names from what is inside', 'button', `<style>.flex { display: flex } .ib { display: inline-block } .contents { display: contents } .table { display: inline-table } .block { display: block } .float { float: left }</style>
      <button id="img-title">a <img src="data:," title="Title"></button><button id="img-none">a <img src="data:,"> b</button><button id="link-title">a <a href="#" title="Title"></a></button><button id="select">a <select><option>One</option><option selected>Two</option></select> b</button><button id="multiple">a <select multiple><option selected>One</option><option selected>Two</option></select> b</button><button id="check">a <input type="checkbox" value="x"> b</button>
      <button id="range">a <input type="range" value="7"> b</button><button id="number">a <input type="number" value="7"> b</button><button id="progress">a <progress value="1" max="2">half</progress> b</button><button id="slider">a <span role="slider" aria-valuenow="5">x</span> b</button><button id="slider-text">a <span role="slider" aria-valuenow="5" aria-valuetext="five">x</span> b</button><button id="textbox">a <span role="textbox">typed</span> b</button><button id="area">a <textarea>typed</textarea> b</button><button id="listbox">a <span role="listbox"><span role="option" aria-selected="true">One</span><span role="option">Two</span></span> b</button><button id="combobox">a <span role="combobox">Chosen</span> b</button>
      <button id="inline-block">a<span class="ib">b</span>c</button><button id="flex">a<span class="flex">b</span>c</button><button id="contents">a<span class="contents">b</span>c</button><button id="block">a<span class="block">b</span>c</button><button id="float">a<span class="float">b</span>c</button><button id="inline-table">a<span class="table">b</span>c</button><button id="br-space">a <br> b</button><button id="lines">a
        <span>b</span>
      </button><button id="table"><table><caption>Cap</caption><tr><td>1</td><td>2</td></tr></table></button><button id="figure"><figure><figcaption>Fig</figcaption>x</figure></button><button id="fieldset"><fieldset><legend>Leg</legend>x</fieldset></button>
      <button id="svg-text"><svg><text>drawn</text></svg></button><button id="svg-deep"><svg><g><title>Deep</title></g></svg></button><button id="svg-both"><svg><title>T</title><text>drawn</text></svg></button><button id="svg-title"><svg title="Title"></svg></button><button id="presentational">a <span role="presentation">b</span></button><button id="iframe">a <iframe title="Frame"></iframe></button><button id="labelledby-inside">a <span aria-labelledby="ref">b</span></button><span id="ref">Ref</span><button id="template">a<template>b</template></button><button id="hidden-attribute">a <span hidden>b</span></button><button id="aria-hidden-false">a <span aria-hidden="false" style="display: none">b</span></button>
      <span id="owned">Owned</span><button id="owns" aria-owns="owned">a</button><span id="hidden-ref" style="display: none">Hidden <span aria-hidden="true">deep</span></span><button id="ref-hidden" aria-labelledby="hidden-ref"></button><span id="ref-label" aria-label="By label">Text</span><button id="ref-to-label" aria-labelledby="ref-label"></button><span id="ref-empty"></span><button id="ref-to-empty" aria-labelledby="ref-empty" aria-label="Aria">X</button><span id="chain" aria-labelledby="ref">Chain</span><button id="ref-chain" aria-labelledby="chain"></button><input id="ref-input" value="Typed"><button id="ref-to-input" aria-labelledby="ref-input"></button><span id="ref-title" title="Title"></span><button id="ref-to-title" aria-labelledby="ref-title"></button><img id="ref-img" alt="Alt" src="data:,"><button id="ref-to-img" aria-labelledby="ref-img"></button>
      <button id="twice" aria-labelledby="ref ref">X</button><button id="label-nbsp" aria-label="a&nbsp; b">X</button><button id="title-space" title=" a  b "></button><button id="visibility-inside" ><span style="visibility: hidden">a <span style="visibility: visible">b</span></span></button><button id="self-hidden" style="display: none">Words <span>in</span></button><button id="parent-opacity"><span style="opacity: 0">seen</span></button><button id="aria-hidden-self" aria-hidden="true">Words</button><button id="labelled-by-button" aria-labelledby="text-button"></button><button id="text-button">Press</button>`);
    it('names with what was typed', () => {
      const [name, heard] = listener();
      put('<button id="range">a <input type="range" class="set"> b</button><button id="number">a <input type="number" class="set" value="1"> b</button><button id="text">a <input class="set" value="1"> b</button><button id="nbsp">a&nbsp;b</button><button id="line">a\nb</button><button id="tab">a\tb</button><img id="nameless" role="none" title="T"><button id="none" role="none" title="T">X</button>');
      cy.get('.set').then(($set) => $set.toArray().forEach((input) => { input.value = '7'; }));
      for (const role of ['button', 'none']) cy.getByRole(role, { name, hidden: true, native: false });
      cy.then(() => note('names', heard()));
      found('a space for another', cy.getByRole('button', { name: 'a b', timeout: 50 }));
    });
    names('names of links', 'link', '<map name="m"><area id="area-none" href="#"><area id="area-title" href="#" title="Title"></map><div id="div" role="link">Text</div><a id="space" href="#">  </a><a id="space-title" href="#" title="Title">  </a>');
    for (const role of ['radio', 'switch', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'treeitem', 'tooltip', 'columnheader', 'rowheader', 'gridcell', 'row', 'rowgroup', 'label', 'legend', 'caption', 'term', 'definition', 'note', 'status', 'alert', 'tabpanel', 'tablist', 'menu', 'article', 'strong', 'code', 'meter', 'slider', 'form', 'navigation', 'comment', 'command', 'text', 'image', 'doc-backlink', 'doc-chapter', 'graphics-document', 'sectionhead', 'nonsense']) {
      names(`name of ${role}`, role, `<div id="text" role="${role}">Text</div><div id="title" role="${role}" title="Title"></div><div id="aria" role="${role}" aria-label="Aria">Text</div>`);
    }
    names('names of search fields', 'searchbox', '<label>Find <input id="a" type="search"></label><input id="b" type="search" placeholder="Place">');
    it('roles, more of them', () => {
      put(`<table id="treegrid" role="treegrid"><tr><td id="td-treegrid">D</td><th id="th-treegrid">H</th></tr></table><table role="presentation"><tr id="tr-plain"><td id="td-plain">D</td></tr></table><div role="grid"><table id="inner"><tr><td id="td-inner">D</td></tr></table></div><table><tr><th id="th-rowgroup" scope="rowgroup">H</th><th id="th-colgroup" scope="colgroup">H</th><td id="td-scope" scope="col">D</td></tr></table>
        <input id="tel" type="tel" list="l"><input id="url" type="url" list="l"><input id="list-nobody" list="nobody"><input id="number-list" type="number" list="l"><datalist id="l"></datalist><select id="multiple-1" multiple size="1"></select><select id="size-2" size="2"></select><select id="size-0" size="0"></select><select id="select-role" role="listbox"></select>
        <section id="section-by" aria-labelledby="h">S</section><section id="section-nobody" aria-labelledby="nobody">S</section><section id="section-empty" aria-label="">S</section><form id="form-by" aria-labelledby="h"></form><form id="form-title" title="T"></form><form id="form-empty" aria-label="" name=""></form><h2 id="h">H</h2>
        <img id="img-label" aria-label="L" alt="" src="data:,"><img id="img-space" alt=" " src="data:,"><a id="a-empty" href="">E</a><a id="a-role" role="link">E</a><input id="text-upper" type="TEXT"><input id="month" type="month"><input id="week" type="week"><input id="local" type="datetime-local"><summary id="summary">S</summary><kbd id="kbd">K</kbd><svg><a id="svg-a" href="#"><text>T</text></a></svg>
        <div id="first-unknown" role="foo bar">D</div><div id="comma" role="foo,button">D</div><a id="a-unknown" href="#" role="foo">A</a><a id="a-generic" href="#" role="generic">A</a><button id="b-same" role="button">B</button><ul role="list" id="ul-same"><li id="li-same" role="listitem">I</li></ul><div id="lines" role="tab
        button">D</div><div id="abstract" role="widget button">D</div><div id="doc" role="doc-chapter button">D</div><div id="graphics" role="graphics-symbol button">D</div><div id="comment" role="comment button">D</div><div id="image" role="image button">D</div><div id="suggestion" role="suggestion button">D</div><div id="text" role="text button">D</div><div id="label" role="label button">D</div><div id="presentation" role="presentation button">D</div>`);
      const roles = 'cell gridcell columnheader rowheader row combobox listbox textbox spinbutton region form img presentation link generic button list listitem tab widget doc-chapter graphics-symbol comment image suggestion text label foo foo,button'.split(' ');
      for (const role of roles) found(role, cy.getByRole(role, { native: false, hidden: true, timeout: 50 }));
      for (const role of ['button', 'link', 'list', 'listitem', 'img', 'listbox']) found(`${role}, native`, cy.getByRole(role, { timeout: 50 }));
    });
    it('labels, mixed', () => {
      const heard = [];
      put(`<label for="a">La</label><input id="a" aria-label="Aa"><label for="b">Lb</label><input id="b" aria-labelledby="ref"><label for="c">Lc</label><input id="c" aria-labelledby="nobody"><label for="d">Ld</label><input id="d" aria-label=""><input id="e" aria-label="Ae" aria-labelledby="nobody"><input id="f" aria-label="Af" aria-labelledby="ref">
        <span id="ref">Ref <button>inner</button> <input value="v"></span><label for="g">Lg <output>o</output><progress>p</progress><meter>m</meter><span role="textbox">s</span><style>x</style><script>y</script></label><input id="g"><input id="h" aria-labelledby="ref ref"><label for="i">L  i <label>in</label></label><input id="i"><label for="j"></label><input id="j"><label for="k">K</label><label for="k">K</label><input id="k"><span id="blank"> </span><input id="l" aria-labelledby="blank"><input id="m" aria-labelledby="blank ref"><label id="n">N <span contenteditable>e</span></label><input id="o" aria-label="  A  o "><label for="p">P <img alt="alt" src="data:,"></label><input id="p">`);
      cy.getByLabelText((text, element) => (heard.some(([id, one]) => id === element?.id && one === text) || heard.push([element?.id, text]), false), { timeout: 50 }).should('not.exist').then(() => note('labels', heard));
      for (const text of ['La', 'Aa', 'Lb', 'Lc', 'Ld', 'K', 'K K', 'L i', 'Ref']) found(text, cy.getByLabelText(text, { timeout: 50 }));
    });
    it('a label outside', () => {
      put('<label for="in">Outside</label><div id="box"><input id="in"></div><div id="shadow"></div>');
      found('scope', cy.get('#box').getByLabelText('Outside', { timeout: 50 }));
      cy.get('#box').within(() => found('within', cy.getByLabelText('Outside', { timeout: 50 })));
      cy.document().then((document) => { document.title = 'The title'; });
      found('document, title', cy.document().getByText('The title', { timeout: 50 }));
      found('window', cy.window().getByText('Outside', { timeout: 50 }));
      found('window, role', cy.window().getByRole('textbox', { timeout: 50 }));
    });
    wrong('nothing on the page', '', () => cy.getByRole('tab', { timeout }));
    wrong('nothing but words', '<div>Words</div>', () => cy.getByRole('tab', { timeout }));
    wrong('nothing but words, with the hidden', '<div>Words</div>', () => cy.getByRole('tab', { hidden: true, timeout }));
    wrong('only hidden things', '<button style="display: none">Hidden</button>', () => cy.getByRole('button', { timeout }));
    wrong('only hidden things, another role', '<button style="display: none">Hidden</button>', () => cy.getByRole('tab', { timeout }));
    wrong('only hidden and by attribute', '<div role="button" style="display: none">Hidden</div>', () => cy.getByRole('button', { timeout }));
    wrong('many of a kind', Array.from({ length: 60 }, (_, index) => `<button>Number ${index}</button>`).join(''), () => cy.getByRole('tab', { timeout }));
    wrong('many kinds', '<h1>1</h1><ul><li>1</li></ul><a href="#">1</a><p>1</p><table><tr><td>1</td><th>1</th></tr></table><input><input type="checkbox"><input type="radio"><select><option>1</option></select><nav></nav><main></main><header></header><footer></footer><article></article><aside></aside><hr><img alt="i" src="data:,"><button>1</button><code>1</code><em>1</em><strong>1</strong><time>1</time><output></output><meter></meter><progress></progress><details></details><dialog open></dialog><figure></figure><input type="range"><input type="number"><input type="search">', () => cy.getByRole('tab', { timeout }));
    wrong('one kind too many', `${'<h1>1</h1><ul><li>1</li></ul><a href="#">1</a><p>1</p><table><tr><td>1</td><th>1</th></tr></table><input><input type="checkbox"><input type="radio"><select><option>1</option></select><nav></nav><main></main><header></header><footer></footer><article></article><hr>'}`, () => cy.getByRole('tab', { timeout }));
    wrong('one name too many', '<button>Same</button>'.repeat(6), () => cy.getByRole('tab', { timeout }));
    wrong('native ones, with the hidden', '<p>1</p>', () => cy.getByRole('button', { hidden: true, timeout }));
    wrong('below the body', '<p>1</p>', () => cy.get('body').getByText('A', { timeout }));
    wrong('within the body', '<p>1</p>', () => cy.get('body').within(() => cy.getByText('A', { timeout })));
    wrong('a long name', `<button>${'long '.repeat(80)}</button>`, () => cy.getByRole('tab', { timeout }));
    wrong('the same name often', '<button>Same</button>'.repeat(5), () => cy.getByRole('tab', { timeout }));
    wrong('a name with quotes', '<button>Say "no" \\ yes</button>', () => cy.getByRole('button', { name: 'Say "yes"', timeout }));
    wrong('a function with a name', '<button>A</button>', () => cy.getByRole('button', { name: function wanted() { return false; }, timeout }));
    wrong('a function with no name', '<button>A</button>', () => cy.getByRole('button', { name: (() => () => false)(), timeout }));
    wrong('a text function with a name', '<button>A</button>', () => cy.getByText(function wanted() { return false; }, { timeout }));
    wrong('a label function', '<button>A</button>', () => cy.getByLabelText(() => false, { timeout }));
    wrong('a label pattern', '<button>A</button>', () => cy.getByLabelText(/b/, { timeout }));
    wrong('a label there and should not be', '<input aria-label="A">', () => cy.getByLabelText('A', { timeout }).should('not.exist'));
    wrong('by attribute, and a name', '<div role="button">A</div><button>B</button>', () => cy.getByRole('button', { name: 'A', native: true, timeout }));
    wrong('by attribute, below an element', '<div id="box"><div role="heading">A</div></div>', () => cy.get('#box').getByRole('heading', { timeout }));
    wrong('below several elements', '<div class="box"></div><div class="box"><p>1</p></div>', () => cy.get('.box').getByText('A', { timeout }));
    wrong('below the document', '<p>1</p>', () => cy.document().getByText('A', { timeout }));
    wrong('below the window, by role', '<p>1</p>', () => cy.window().getByRole('tab', { timeout }));
    wrong('below nothing', '<p>1</p>', () => cy.get('.box', { timeout }).getByText('A', { timeout }));
    wrong('below what may be nothing', '<p>1</p>', () => cy.getByText('B', { timeout }).getByText('A', { timeout }));
    wrong('within, of text', '<div id="box"><p>1</p></div>', () => cy.get('#box').within(() => cy.getByText('A', { timeout })));
    wrong('a length of nothing', '<p>1</p>', () => cy.getByText('A', { timeout }).should('have.length', 2));
    wrong('a class of nothing', '<p>1</p>', () => cy.getByText('A', { timeout }).should('have.class', 'x'));
    wrong('hidden and should not be', '<p>1</p>', () => cy.getByRole('paragraph', { hidden: true, native: false, name: '', timeout }).should('not.exist'));
    wrong('a stale subject', '<button id="b">B</button>', () => cy.getByRole('button').then(($button) => { $button.remove(); return $button; }).getByText('A', { timeout }));
    wrong('role of a string', '<p>1</p>', () => cy.wrap('a').getByRole('button', { timeout }));
    wrong('label of a number', '<p>1</p>', () => cy.wrap(1).getByLabelText('A', { timeout }));
    for (const option of ['level', 'checked', 'selected', 'pressed', 'expanded', 'current', 'busy', 'value', 'description', 'queryFallbacks', 'exact', 'selector', 'ignore', 'normalizer', 'trim', 'collapseWhitespace', 'suggest', 'container', 'withinSubject', 'matchCase', 'text', 'foo', 'name', 'hidden', 'native', 'role']) {
      for (const value of [true, 1]) {
        wrong(`role with ${option}: ${value}`, '<p>1</p>', () => cy.getByRole('tab', { [option]: value, timeout }));
        wrong(`text with ${option}: ${value}`, '<p>1</p>', () => cy.getByText('A', { [option]: value, timeout }));
        wrong(`label with ${option}: ${value}`, '<p>1</p>', () => cy.getByLabelText('A', { [option]: value, timeout }));
      }
    }
    wrong('level of another role', '<p>1</p>', () => cy.getByRole('heading', { level: 3, timeout }));
    wrong('level as undefined', '<p>1</p>', () => cy.getByRole('heading', { level: undefined, timeout }));
    wrong('pressed: false', '<p>1</p>', () => cy.getByRole('button', { pressed: false, timeout }));
    wrong('two options', '<p>1</p>', () => cy.getByRole('button', { foo: 1, level: 2, timeout }));
    wrong('an option and a role', '<p>1</p>', () => cy.getByRole('', { foo: 1, timeout }));
    wrong('an option and a name', '<p>1</p>', () => cy.getByRole('button', { foo: 1, name: null, hidden: 1, native: 1, timeout }));
    wrong('hidden and native', '<p>1</p>', () => cy.getByRole('tab', { name: null, hidden: 1, native: 1, timeout }));
    wrong('native and a name', '<p>1</p>', () => cy.getByRole('tab', { name: null, native: true, timeout }));
    wrong('a time that is none', '<p>1</p>', () => cy.getByRole('tab', { timeout: 'long' }));
    wrong('shadows that are none', '<p>1</p>', () => cy.getByRole('tab', { includeShadowDom: 'yes', timeout }));
    wrong('log that is none', '<p>1</p>', () => cy.getByRole('tab', { log: 1, timeout }));
    it('is in the log, more', () => {
      const logs = [];
      put('<button id="a">One</button>');
      cy.on('log:added', ({ name, message }) => /^getBy/.test(name) && logs.push([name, message]));
      cy.getByRole('button', { hidden: true });
      cy.getByRole('button', { name: /one/i });
      cy.getByRole('button', { name: 'One', hidden: true });
      cy.getByRole('button', { name: 'One', timeout: 2000 });
      cy.getByRole('button', { timeout: 2000 });
      cy.getByRole('button', {});
      cy.getByText(() => true);
      cy.getByText('One', { timeout: 2000, exact: true });
      cy.then(() => note('logs', logs));
    });
  });

  it('has these queries', () => {
    note('names', [...function* () { for (const name in cy) if (/^(get|find|query)(All)?By/.test(name)) yield name; }()].sort());
  });
});
