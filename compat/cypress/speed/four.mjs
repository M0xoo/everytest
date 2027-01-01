import { join } from 'node:path';
import same from '../cypress-same/suite.mjs';

const [everytest, cypress] = same.tools;

/** Four files at once. Cypress has that only with an account, so its users start several runs and share the files out. */
export default {
  ...same,
  name: 'TodoMVC, the same Cypress files, four at once',
  atOnce: [4],
  tools: [
    everytest,
    {
      ...cypress,
      how: 'no video, four runs at once with a quarter of the files each',
      isSerial: false,
      run: (how) => {
        const { command, env } = cypress.run(how);
        return { command: how.only ? command : [process.execPath, join(import.meta.dirname, 'quarters.mjs'), ...command], env };
      },
    },
  ],
};
