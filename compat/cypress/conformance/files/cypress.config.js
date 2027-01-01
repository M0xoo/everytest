const { defineConfig } = require('cypress');
const { appendFileSync } = require('node:fs');

// No `baseUrl`: pages are files of the project.
module.exports = defineConfig({
  video: false,
  defaultCommandTimeout: 1000,
  e2e: {
    supportFile: '../cypress/support/e2e.js',
    setupNodeEvents(on) {
      on('task', { facts: (entry) => (appendFileSync(process.env.FACTS, `${JSON.stringify(entry)}\n`), null) });
    },
  },
});
