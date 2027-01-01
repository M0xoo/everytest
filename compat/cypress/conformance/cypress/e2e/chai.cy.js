// Each assertion with a subject it holds for, and one it does not, and what is said about both.
const cases = [
  ['equal', [1, 2], 1], ['eq', [1, '1'], 1], ['deep.equal', [{ a: 1 }, { a: 2 }], { a: 1 }], ['eql', [[1], [2]], [1]],
  ['be.true', [true, 1]], ['be.false', [false, 0]], ['be.null', [null, 0]], ['be.undefined', [undefined, null]], ['be.ok', [1, 0]],
  ['be.NaN', [NaN, 1]], ['exist', [1, null]], ['be.empty', [[], [1]]], ['be.empty', ['', 'a']], ['be.empty', [{}, { a: 1 }]],
  ['be.a', ['x', 1], 'string'], ['be.an', [[], {}], 'array'], ['be.instanceOf', [new Date(0), {}], Date],
  ['be.greaterThan', [2, 1], 1], ['be.gt', [2, 1], 1], ['be.at.least', [1, 0], 1], ['be.gte', [1, 0], 1], ['be.lessThan', [0, 1], 1], ['be.lt', [0, 1], 1],
  ['be.at.most', [1, 2], 1], ['be.lte', [1, 2], 1], ['be.within', [2, 9], 1, 3], ['be.closeTo', [1.05, 2], 1, 0.1], ['be.oneOf', [1, 3], [1, 2]],
  ['include', ['abc', 'xyz'], 'b'], ['include', [[1, 2], [3]], 1], ['include', [{ a: 1, b: 2 }, { a: 2 }], { a: 1 }], ['contain', ['abc', 'xyz'], 'b'],
  ['deep.include', [[{ a: 1 }], [{ a: 2 }]], { a: 1 }], ['match', ['abc', 'xyz'], /b/], ['have.length', [[1], [1, 2]], 1], ['have.length', ['ab', 'abc'], 2],
  ['have.lengthOf', [[1], []], 1], ['have.length.greaterThan', [[1, 2], [1]], 1], ['have.length.gt', [[1, 2], [1]], 1], ['have.length.at.least', [[1], []], 1], ['have.length.lte', [[1], [1, 2]], 1],
  ['have.length.within', [[1], []], 1, 2], ['have.property', [{ a: 1 }, {}], 'a'], ['have.property', [{ a: 1 }, { a: 2 }], 'a', 1], ['have.nested.property', [{ a: { b: 1 } }, { a: {} }], 'a.b'],
  ['deep.property', [{ a: { b: 1 } }, {}], 'a', { b: 1 }], ['have.own.property', [{ a: 1 }, {}], 'a'], ['have.keys', [{ a: 1, b: 2 }, { a: 1 }], 'a', 'b'], ['have.all.keys', [{ a: 1, b: 2 }, { a: 1 }], 'a', 'b'], ['have.any.keys', [{ a: 1 }, { c: 1 }], 'a', 'b'],
  ['include.keys', [{ a: 1, b: 2 }, { b: 1 }], 'a'], ['have.members', [[1, 2], [1]], [2, 1]], ['include.members', [[1, 2, 3], [1]], [2, 1]], ['have.ordered.members', [[1, 2], [2, 1]], [1, 2]], ['have.deep.members', [[{ a: 1 }], [{ a: 2 }]], [{ a: 1 }]],
  ['startWith', ['abc', 'xyz'], 'a'], ['satisfy', [2, 1], (n) => n > 1], ['include.string', ['abc', 'x'], 'b'], ['be.finite', [1, Infinity]], ['be.sealed', [Object.seal({}), {}]], ['be.frozen', [Object.freeze({}), {}]], ['respondTo', [{ a() {} }, {}], 'a'],
];
const show_ = (value) => (typeof value === 'function' ? value.name || 'function' : value instanceof RegExp ? String(value) : value);

describe('plain values', () => {
  cases.forEach(([chainer, [good, bad], ...rest], index) => {
    it(`${index} ${chainer}`, () => {
      const said = (subject, name) => {
        let message = 'holds';
        try {
          const words = name.split('.');
          let chain = expect(subject).to;
          for (const word of words.slice(0, -1)) chain = chain[word];
          const last = chain[words.at(-1)];
          if (rest.length || typeof last === 'function' && !['ok', 'true', 'false', 'null', 'undefined', 'NaN', 'exist', 'empty', 'finite', 'sealed', 'frozen'].includes(words.at(-1))) last.apply(chain, rest);
        } catch (error) {
          message = `${error.name}: ${error.message}`;
        }
        note(`${name} ${JSON.stringify(rest.map(show_))}`, message);
      };
      for (const name of [chainer, `not.${chainer}`]) for (const subject of [good, bad]) said(subject, name);
      cy.wrap(good).should(chainer, ...rest);
      cy.wrap(bad).should(`not.${chainer}`, ...rest);
    });
  });
  it('assert', () => {
    assert(true, 'fine');
    assert.equal(1, 1);
    assert.isTrue(true);
    assert.deepEqual({ a: 1 }, { a: 1 });
    assert.include('abc', 'b');
    try { assert.equal(1, 2, 'named'); } catch (error) { note('named', error); }
    try { expect(1, 'also named').to.equal(2); } catch (error) { note('expect named', error); }
    try { assert.fail('no'); } catch (error) { note('fail', error); }
    try { expect(() => { throw new Error('x'); }).to.not.throw(); } catch (error) { note('throw', error); }
    expect(() => { throw new Error('x'); }).to.throw('x');
    expect(Promise.resolve(1)).to.be.a('promise');
  });
  it('can be added to', () => {
    chai.use((_chai, utils) => {
      _chai.Assertion.addMethod('evenly', function (by) { this.assert(this._obj % by === 0, 'expected #{this} to divide by #{exp}', 'expected #{this} not to divide by #{exp}', by); });
      note('utils', typeof utils.flag);
    });
    expect(4).to.be.evenly(2);
    cy.wrap(9).should('be.evenly', 3);
    failsWith('divide');
    cy.wrap(9, { timeout: 100 }).should('be.evenly', 2);
  });
});

const page = `<div id="a" class="one two" title="t" data-n="5" style="color: rgb(1, 2, 3); width: 50px"><b>text</b> more</div><p id="e"></p>
  <input id="i" value="v"><input id="c" type="checkbox" checked><input id="u" type="checkbox"><button id="d" disabled>x</button>
  <select><option id="s" selected>1</option><option id="n">2</option></select><p id="h" style="display:none">h</p><input id="r" readonly>`;
const elements = [
  ['have.text', '#a', 'text more'], ['have.text', '#a', 'text'], ['contain.text', '#a', 'ex'], ['include.text', '#a', 'no'], ['contain', '#a', 'text'], ['contain', '#a', 'nope'], ['include', '#a', 'text'],
  ['have.html', '#a', '<b>text</b> more'], ['contain.html', '#a', '<b>'], ['have.attr', '#a', 'title'], ['have.attr', '#a', 'title', 't'], ['have.attr', '#a', 'title', 'x'], ['have.attr', '#a', 'nope'],
  ['have.prop', '#a', 'id', 'a'], ['have.prop', '#a', 'id', 'x'], ['have.css', '#a', 'color', 'rgb(1, 2, 3)'], ['have.css', '#a', 'color', 'red'], ['have.css', '#a', 'width', '50px'], ['have.data', '#a', 'n', 5], ['have.data', '#a', 'n', '5'],
  ['have.class', '#a', 'one'], ['have.class', '#a', 'one two'], ['have.class', '#a', 'three'], ['have.id', '#a', 'a'], ['have.id', '#a', 'b'], ['have.value', '#i', 'v'], ['have.value', '#i', 'x'], ['contain.value', '#i', 'v'],
  ['be.visible', '#a'], ['be.visible', '#h'], ['be.hidden', '#h'], ['be.hidden', '#a'], ['be.checked', '#c'], ['be.checked', '#u'], ['be.disabled', '#d'], ['be.disabled', '#i'], ['be.enabled', '#i'], ['be.enabled', '#d'],
  ['be.selected', '#s'], ['be.selected', '#n'], ['be.empty', '#e'], ['be.empty', '#a'], ['exist', '#a'], ['have.descendants', '#a', 'b'], ['have.descendants', '#a', 'i'], ['match', '#a', 'div'], ['match', '#a', 'p'], ['be.focused', '#i'], ['have.focus', '#i'],
  ['have.length', '#a', 1], ['have.length', '#a', 2], ['have.length.at.least', '#a', 1], ['be.readonly', '#r'], ['have.property', '#a', 'length'], ['have.length.gt', '#a', 3],
];
describe('elements', { defaultCommandTimeout: 60 }, () => {
  elements.forEach(([chainer, selector, ...rest], index) => {
    for (const name of [chainer, `not.${chainer}`]) {
      it(`${index} ${selector} ${name} ${rest.join(' ')}`, () => {
        cy.on('fail', (error) => note('said', error.message));
        show(page);
        cy.get(selector, { timeout: 60 }).should(name, ...rest).then(() => note('said', 'holds'));
      });
    }
  });
});
