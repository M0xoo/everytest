import { join } from 'node:path';
import web, { REPAIRED } from '../web/suite.mjs';
import chrome from '../web-chrome/suite.mjs';

const cypress = chrome.tools.find(({ name }) => name === 'Cypress');
const everytest = chrome.tools.find(({ name }) => name === 'EveryTest');
const folder = '../web-chrome/cypress';

/** The very same Cypress files in both tools, one test after another. */
export default {
  ...web,
  name: 'TodoMVC, the same Cypress files',
  atOnce: [1],
  prepare: chrome.prepare,
  servers: chrome.servers,
  tools: [
    {
      ...everytest,
      folder,
      repeat: cypress.repeat,
      edit: { file: cypress.edit.file, right: cypress.edit.right, wrong: cypress.edit.wrong },
      run: ({ everytest: binary, report, warm, only, atOnce }) => ({
        command: [binary, 'check', ...(warm ? [] : ['--no-session']), '-j', String(atOnce), '--reporter', 'list,junit', ...(only ? ['clearing', '-g', REPAIRED] : [])],
        env: { PLAYWRIGHT_JUNIT_OUTPUT_FILE: join(report, 'report.xml') },
      }),
    },
    { ...cypress, folder },
  ],
};
