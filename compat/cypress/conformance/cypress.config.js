const { defineConfig } = require('cypress');
const { appendFileSync } = require('node:fs');
const { leave } = require('./leave');
const { major } = require('./version');

const seen = [];
const events = [];

module.exports = defineConfig({
  video: false,
  defaultCommandTimeout: 1000,
  requestTimeout: 1000,
  ...(major < 16 ? { env: { fromEnv: 'yes', nested: { deep: 1 } } } : { env: { fromEnv: 'yes', nested: { deep: 1 } }, expose: { shown: 'yes' } }),
  e2e: {
    // `Cypress.require` in `cy.origin`
    experimentalOriginDependencies: true,
    baseUrl: `http://localhost:${process.env.APP_PORT || 4600}`,
  
    setupNodeEvents(on, config) {
      on('task', {
        // What a test saw, for the comparison.
        facts: (entry) => (appendFileSync(process.env.FACTS, `${JSON.stringify(entry)}\n`), null),
        leave: ({ test, value }) => (leave(test, value), null),
        double: (value) => value * 2,
        remember: (value) => (seen.push(value), seen.length),
        remembered: () => seen,
        nothing: () => undefined,
        nil: () => null,
        breaks: () => { throw new Error('the task broke'); },
        rejects: async () => { throw new TypeError('the task rejected'); },
        slow: (ms) => new Promise((resolve) => setTimeout(resolve, ms, 'done')),
        shape: (value) => ({ type: typeof value, isArray: Array.isArray(value), keys: Object.keys(value ?? {}) }),
        events: () => events.splice(0),
      });
      on('task', { second: () => 'another handler' });
      on('before:spec', (spec) => void events.push(['before:spec', spec.name]));
      on('after:screenshot', (details) => {
        events.push(['after:screenshot', details.name ?? null, details.testFailure]);
      });
      on('after:spec', (spec, results) => {
        appendFileSync(process.env.FACTS, `${JSON.stringify({ title: `after:spec ${spec.name}`, facts: [['stats', { ...results.stats, startedAt: 0, endedAt: 0, duration: 0, wallClockStartedAt: 0, wallClockEndedAt: 0, wallClockDuration: 0 }]] })}\n`);
      });
      config.taskTimeout = 2000;
      return config;
    },
  },
});
