// Fails a test of a Cypress project, fixes it or its app, and checks what the next run does again and what it does not.
import { createServer } from 'node:http';
import { expect, Project, test as base } from '../project';

const SPEC = `const word = 'right';
let user;
beforeEach(() => {
  cy.request('POST', '/api');
  cy.fixture('user').then((one) => { user = one; });
});
afterEach(() => {
  cy.request('/after');
});
it('buys', () => {
  cy.intercept('/count', (request) => request.reply(user.step)).as('count');
  cy.visit('/');
  cy.get('#name').fill(user.name + Date.now() + Math.random());
  cy.wait(1100);
  cy.get('a').then(($link) => {
    expect($link.text()).to.equal('Next');
    cy.wrap($link).click();
  });
  cy.get('h1').should('have.text', 'Second');
  cy.get('button').click();
  cy.wait('@count');
  cy.get('#total').should('have.text', '1').as('total');
  cy.get('#end').should('have.text', word);
  cy.get('@total').should('have.text', '1');
});
`;

const PAGES = {
  '/': '<h1>First</h1><input id="name"><a href="/second">Next</a>',
  '/second': `<h1>Second</h1><p id="total">0</p><p id="end">wrong</p>
<button onclick="fetch('/count').then((answer) => answer.text()).then((text) => (total.textContent = Number(total.textContent) + Number(text)))">Add</button>`,
};

class Shop {
  pages: Record<string, string> = { ...PAGES };
  log: string[] = [];

  constructor(private project: Project) {}

  edit(from: string, to: string) {
    this.project.edit('cypress/e2e/a.cy.js', from, to);
  }

  /** Runs the test and answers what it printed and what the server saw meanwhile. */
  async run(...given: string[]) {
    this.log = [];
    const { said, exitCode } = await this.project.checkAgain(...given);
    const end = this.log.indexOf('GET /after');
    // A run lets go of the kept test after it carried on, and before it runs everything once.
    return { said, exitCode, log: this.log, carriedOn: this.log.slice(0, end), afterwards: this.log.slice(end + 1) };
  }
}

const WHOLE_RUN = ['POST /api', 'GET /', 'GET /second', 'GET /after'];
const FAILED_RUN = WHOLE_RUN.slice(0, -1);

const test = base.extend<{ shop: Shop }>({
  shop: async ({ project }, use) => {
    const shop = new Shop(project);
    const server = createServer(({ method, url }, response) => {
      if (url === '/favicon.ico') return response.end();
      shop.log.push(`${method} ${url}`);
      response.setHeader('content-type', 'text/html').end(shop.pages[url!] ?? 'made');
    });
    await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
    const { port } = server.address() as { port: number };
    project.write({
      'package.json': '{ "devDependencies": { "cypress": "16.7.0" } }',
      'cypress.config.js': `module.exports = { e2e: { baseUrl: 'http://127.0.0.1:${port}', defaultCommandTimeout: 700 } };`,
      'cypress/support/e2e.js': `Cypress.Commands.add('fill', { prevSubject: true }, (subject, text) => { cy.wrap(subject).type(text); });`,
      'cypress/fixtures/user.json': '{ "name": "Ada", "step": "1" }',
      'cypress/e2e/a.cy.js': SPEC,
    });
    await use(shop);
    server.closeAllConnections();
    server.close();
  },
});

test('the test is fixed: only what is left runs, then everything once', async ({ shop }) => {
  const first = await shop.run();
  expect(first.exitCode).toBe(1);
  expect(first.log).toEqual(FAILED_RUN);
  expect(first.said).toContain('It waits where it stopped');
  shop.edit("'have.text', word", "'have.text', 'wrong'");
  const second = await shop.run();
  expect(second.said).toContain('Carried on from where the test stopped:\n');
  expect(second.carriedOn).toEqual([]);
  expect(second.afterwards).toEqual(WHOLE_RUN);
  expect(second.exitCode).toBe(0);
});

test('the app is fixed: its page loads again, and what came before does not', async ({ shop }) => {
  await shop.run();
  shop.pages['/second'] = PAGES['/second'].replace('wrong', 'right');
  const second = await shop.run();
  expect(second.said).toMatch(/Carried on with the app as it is now, and \d steps? done again/);
  expect(second.carriedOn).toEqual(['GET /second']);
  expect(second.exitCode).toBe(0);
});

test('a click whose assertion fails is not done twice', async ({ shop }) => {
  shop.edit("cy.get('button').click();", "cy.get('button').click().should('have.text', 'Buy');");
  const first = await shop.run();
  expect(first.said).toContain("to have text 'Buy'");
  shop.edit("'Buy'", "'Add'");
  shop.edit("'have.text', word", "'have.text', 'wrong'");
  const second = await shop.run();
  expect(second.said).toContain('Carried on from where the test stopped:\n');
  expect(second.carriedOn).toEqual([]);
  expect(second.exitCode).toBe(0);
});

test('it stops again further on', async ({ shop }) => {
  shop.edit("'1').as('total')", "'2').as('total')");
  await shop.run();
  shop.edit("'2').as('total')", "'1').as('total')");
  const second = await shop.run();
  expect(second.said).toMatch(/Carried on[^]*✗ cy\.get[^]*#end[^]*carries on from there/);
  expect(second.log).toEqual([]);
  shop.edit("'have.text', word", "'have.text', 'wrong'");
  const third = await shop.run();
  expect(third.carriedOn).toEqual([]);
  expect(third.exitCode).toBe(0);
});

test('nothing is fixed: it starts over, and fails', async ({ shop }) => {
  await shop.run();
  const second = await shop.run();
  expect(second.said).toContain('Starting over: it stopped at the same step again');
  expect(second.afterwards).toEqual(FAILED_RUN);
  expect(second.exitCode).toBe(1);
});

for (const [what, from, to, why] of [
  ['an earlier command', "cy.wait(1100)", "cy.wait(1200)", 'the test changed before the step it stopped at'],
  ['a hook', "'POST', '/api'", "'PUT', '/api'", 'changed outside of this test'],
]) {
  test(`${what} is changed: it starts over`, async ({ shop }) => {
    await shop.run();
    shop.edit(from, to);
    const second = await shop.run();
    expect(second.said).toMatch(new RegExp(`Starting over: [^\\n]*${why}`));
    expect(second.afterwards.length).toBe(FAILED_RUN.length);
  });
}

test('a callback that changes the page itself is never done twice: the test is not kept', async ({ shop }) => {
  shop.edit('cy.wrap($link).click();', '$link[0].click();');
  const first = await shop.run();
  expect(first.exitCode).toBe(1);
  expect(first.said).not.toContain('It waits where it stopped');
  expect(first.log).toEqual(WHOLE_RUN);
});
