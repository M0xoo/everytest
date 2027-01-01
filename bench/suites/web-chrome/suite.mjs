import { join } from 'node:path';
import web, { browserIn, REPAIRED } from '../web/suite.mjs';

/** Cypress cannot drive the headless shell of the web suite, so here both drive the same whole Chrome. */
export default {
  ...web,
  name: 'TodoMVC in a whole Chrome',
  servers: ['../web/server.mjs'],
  prepare({ tools, must, work }) {
    must('npx', ['--yes', 'playwright@1.66.1', 'install', '--with-deps', '--no-shell', 'chromium'], work);
    const cypress = tools.find((tool) => tool.name === 'Cypress');
    if (cypress) {
      must('npx', ['cypress', 'install'], cypress.at);
      must('npx', ['cypress', 'verify'], cypress.at);
    }
    const BROWSER = browserIn('chromium-', '/chrome');
    return { BROWSER, EVERYTEST_CHROMIUM: BROWSER };
  },
  tools: [
    { ...web.tools.find(({ name }) => name === 'EveryTest'), folder: '../web/playwright' },
    {
      name: 'Cypress',
      version: '16.7.0',
      how: 'no video, one file after another',
      folder: 'cypress',
      isSerial: true,
      repeat: { files: /\.cy\.js$/ },
      edit: { file: 'cypress/e2e/clearing.cy.js', right: "'2 items left'", wrong: "'3 items left'", only: ["it('deletes a todo'", "it.only('deletes a todo'"] },
      run: ({ at, report, browser, only }) => ({
        command: [join(at, 'node_modules/.bin/cypress'), 'run', '--browser', browser, '--reporter', 'junit', '--reporter-options', `mochaFile=${join(report, '[hash].xml')}`,
          ...(only ? ['--spec', 'cypress/e2e/clearing.cy.js'] : [])],
      }),
    },
  ],
};
