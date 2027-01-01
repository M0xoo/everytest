const { defineConfig } = require('cypress');
const { appendFileSync } = require('node:fs');

module.exports = defineConfig({
  video: false,
  screenshotOnRunFailure: false,
  defaultCommandTimeout: 1000,
  component: {
    devServer: { framework: 'create-react-app', bundler: 'webpack' },
    setupNodeEvents(on) {
      on('task', { facts: (entry) => (appendFileSync(process.env.FACTS, `${JSON.stringify(entry)}\n`), null) });
    },
  },
});
