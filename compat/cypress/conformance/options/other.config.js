const { defineConfig } = require('cypress');
const { appendFileSync } = require('node:fs');

// The command line names this file, and changes some of what it says.
module.exports = defineConfig({
  video: false,
  viewportWidth: 700,
  env: { config: 'config', both: 'config' },
  e2e: {
    supportFile: '../cypress/support/e2e.js',
    defaultCommandTimeout: 1000,
    setupNodeEvents(on, config) {
      const { viewportWidth, viewportHeight, defaultCommandTimeout, retries, env } = config;
      on('task', { facts: (entry) => (appendFileSync(process.env.FACTS, `${JSON.stringify(entry)}\n`), null), told: () => ({ viewportWidth, viewportHeight, defaultCommandTimeout, retries, env }) });
    },
  },
});
