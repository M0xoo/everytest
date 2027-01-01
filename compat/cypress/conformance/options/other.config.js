const { defineConfig } = require('cypress');
const { appendFileSync, readdirSync, readFileSync } = require('node:fs');
const { join } = require('node:path');

/** What reporters have written, without what is different each time. */
const written = () => {
  const folder = join(__dirname, 'cypress/written');
  const steady = (text) =>
    text
      .replace(/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/g, 'uuid')
      .replace(/(time|timestamp)="[^"]*"/g, '$1="…"')
      .replace(/"(duration|start|end)": ?("[^"]*"|\d+)/g, '"$1":"…"')
      // Cypress has a Mocha of its own for reporters, EveryTest takes the project's.
      .replace(/("mocha": \{\s+"version": )"[^"]*"/, '$1"…"')
      // Each prints the code of a test with its own quotes and lines.
      .replace(/("code": )"((?:[^"\\]|\\.)*)"/g, (_, name, code) => `${name}"${code.replace(/\\[nt"]|['()\s]/g, '')}"`)
      .replace(/(\n|\\n)\s+at .*?(?=\n|\\n|"|\]\])/g, '')
      .replaceAll(JSON.stringify(__dirname).slice(1, -1), '');
  return readdirSync(folder).map((name) => [name.replace(/[0-9a-f]{32}/, 'hash'), steady(readFileSync(join(folder, name), 'utf8'))]).sort((one, other) => (one.join() < other.join() ? -1 : 1));
};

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
      on('task', { facts: (entry) => (appendFileSync(process.env.FACTS, `${JSON.stringify(entry)}\n`), null), written, told: () => ({ viewportWidth, viewportHeight, defaultCommandTimeout, retries, env }) });
    },
  },
});
