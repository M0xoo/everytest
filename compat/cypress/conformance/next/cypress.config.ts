import { appendFileSync } from 'node:fs';
import { defineConfig } from 'cypress';

export default defineConfig({
  video: false,
  screenshotOnRunFailure: false,
  defaultCommandTimeout: 1000,
  component: {
    specPattern: 'parts/*.cy.tsx',
    devServer: { framework: 'next', bundler: 'webpack' },
    setupNodeEvents(on, config) {
      on('task', { facts: (entry) => (appendFileSync(process.env.FACTS!, `${JSON.stringify(entry)}\n`), null) });
      return config;
    },
  },
});
