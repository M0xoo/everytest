// Commands of plugins that ask again themselves until what is said behind them holds.
import 'cypress-pipe';
import 'cypress-xpath';

const grows = (after = 3) => {
  let turns = 0;
  return () => ++turns >= after ? after : turns;
};

Cypress.Commands.add('reading', { prevSubject: 'optional' }, (subject, read, { callbacks, ...options } = {}) => {
  const turn = () =>
    Cypress.Promise.try(() => read(subject)).then((value) => {
      const answer = cy.verifyUpcomingAssertions(value, options, { onRetry: turn, ...callbacks });
      note('a promise', typeof answer.then);
      return answer;
    });
  return turn().then((value) => {
    note('inside', value);
    note('options', Object.keys(options).filter((key) => !key.startsWith('_')).sort());
    return value;
  });
});

Cypress.Commands.add('patient', (read, options = {}) => {
  const turn = () =>
    Cypress.Promise.try(read).catch((error) => {
      options.error = error;
      return cy.retry(turn, options);
    });
  return turn();
});

const LIST = '<ul><li class="a">one</li><li class="b" title="t">two</li></ul><p id="p">text</p>';
const LATER = '<main></main><script>setTimeout(() => { document.querySelector("main").innerHTML = "<b id=late>late</b>" }, 300)</script>';

describe('assertions behind a command that asks again itself', () => {
  it('holds after some turns', () => {
    cy.reading(grows()).should('eq', 3).then((value) => note('behind', value));
  });
  it('without one', () => {
    cy.reading(grows()).then((value) => note('behind', value));
  });
  it('several, and a callback', () => {
    let calls = 0;
    cy.reading(grows(4))
      .should('be.gt', 1)
      .and((value) => {
        calls++;
        expect(value).to.eq(4);
      })
      .then((value) => note('behind', [value, calls]));
  });
  it('one that hands on something else', () => {
    show(LIST);
    cy.reading(() => Cypress.$(cy.state('document')).find('.b')).should('have.attr', 'title').and('eq', 't').then((value) => note('behind', value));
  });
  it('behind a subject', () => {
    show(LIST);
    cy.get('ul').reading((list) => list.find('li')).should('have.length', 2).first().should('have.class', 'a');
  });
  it('an element that comes later', () => {
    show(LATER);
    cy.reading(() => Cypress.$(cy.state('document')).find('#late')).then((value) => note('behind', value));
  });
  it('an element that is not there', () => {
    show(LIST);
    cy.reading(() => Cypress.$(cy.state('document')).find('#no')).should('not.exist');
  });
  it('nothing, and nobody minds', () => {
    show(LIST);
    cy.reading(() => Cypress.$(cy.state('document')).find('#no'), { callbacks: { ensureExistenceFor: false } }).then((value) => note('behind', value.length));
  });
  it('never holds', () => {
    failsWith('Timed out retrying after 200ms', 'expected 3 to equal 9');
    cy.reading(grows(), { timeout: 200 }).should('eq', 9);
  });
  it('an element that never comes', () => {
    failsWith('Timed out retrying after 200ms');
    show(LIST);
    cy.reading(() => Cypress.$(cy.state('document')).find('#no'), { timeout: 200 });
  });
  it('without a way to ask again', () => {
    failsWith('expected 1 to equal 3');
    cy.reading(grows(), { callbacks: { onRetry: undefined } }).should('eq', 3);
  });
  it('says itself what is wrong', () => {
    failsWith('in other words');
    cy.reading(grows(), {
      timeout: 200,
      callbacks: {
        onFail(error) {
          note('told', error.message);
          error.message = 'in other words';
        },
      },
    }).should('eq', 9);
  });
  it('asks again what threw', () => {
    const next = grows();
    cy.patient(() => {
      const value = next();
      if (value < 3) throw new Error(`only ${value}`);
      return value;
    }).then((value) => note('behind', value));
  });
  it('throws for ever', () => {
    failsWith('Timed out retrying after 200ms', 'not yet');
    cy.patient(
      () => {
        throw new Error('not yet');
      },
      { timeout: 200 },
    );
  });
});

describe('xpath', () => {
  it('finds', () => {
    show(LIST);
    cy.xpath('//li').should('have.length', 2).then((found) => note('found', found));
    cy.xpath('//li[2]').should('have.text', 'two').click().should('have.class', 'b');
    cy.get('ul').xpath('./li').first().should('have.text', 'one');
    cy.get('ul').within(() => cy.xpath('./li').should('have.length', 2));
  });
  it('words and numbers', () => {
    show(LIST);
    cy.xpath('string(//li[1])').should('eq', 'one');
    cy.xpath('count(//li)').should('eq', 2).then((value) => note('behind', value));
    cy.xpath('boolean(//li)').should('eq', true);
  });
  it('comes later', () => {
    show(LATER);
    cy.xpath('//b').should('have.text', 'late');
  });
  it('is not there', () => {
    show(LIST);
    cy.xpath('//table').should('not.exist');
  });
  it('never comes', () => {
    failsWith('Timed out retrying after 200ms', '//table');
    show(LIST);
    cy.xpath('//table', { timeout: 200 });
  });
  it('has another text', () => {
    failsWith('Timed out retrying after 200ms', 'three');
    show(LIST);
    cy.xpath('//li[2]', { timeout: 200 }).should('have.text', 'three');
  });
});

describe('pipe', () => {
  it('asks again', () => {
    show(LATER);
    cy.get('main').pipe((main) => main.find('b').text()).should('eq', 'late').then((value) => note('behind', value));
  });
  it('asks again what throws', () => {
    const next = grows();
    cy.wrap({}).pipe(() => {
      const value = next();
      if (value < 3) throw new Error('not yet');
      return value;
    }).should('eq', 3);
  });
  it('clicks until it works', () => {
    show('<button>x</button><script>let n = 0; document.querySelector("button").onclick = (e) => { if (++n > 2) e.target.className = "done" }</script>');
    cy.get('button').pipe((button) => button.trigger('click')).should('have.class', 'done');
  });
  it('commands inside', () => {
    show(LIST);
    cy.get('ul').pipe((list) => cy.wrap(list).find('li')).should('have.length', 2);
  });
  it('never holds', () => {
    failsWith('Timed out retrying after 200ms', 'other');
    show(LIST);
    cy.get('#p').pipe((text) => text.text(), { timeout: 200 }).should('eq', 'other');
  });
});
