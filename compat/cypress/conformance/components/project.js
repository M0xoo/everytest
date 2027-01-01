// What both projects here share. The one with React says more of itself in `react.config.js`, the one with Vue in `vue.config.js`, and files that cannot be read are in `broken.config.js`.
const { defineConfig } = require('cypress');
const { appendFileSync } = require('node:fs');
const { join } = require('node:path');

exports.project = (framework, plugin, mount, folder = framework) =>
  defineConfig({
    video: false,
    screenshotOnRunFailure: false,
    defaultCommandTimeout: 1000,
    fixturesFolder: 'support',
    e2e: { specPattern: '**/pages.cy.js' },
    component: {
      specPattern: `${folder}/*.cy.{js,jsx}`,
      supportFile: 'support/component.js',
      indexHtmlFile: 'support/index.html',
      devServer: {
        framework,
        bundler: 'vite',
        viteConfig: async () => ({
          configFile: false,
          plugins: [(await import(plugin)).default()],
          resolve: { alias: { '@parts': join(__dirname, folder), 'the-mount': mount } },
          define: { __BUILT__: JSON.stringify('by the config') },
        }),
      },
      setupNodeEvents(on, config) {
        on('task', { facts: (entry) => (appendFileSync(process.env.FACTS, `${JSON.stringify(entry)}\n`), null) });
        return config;
      },
    },
  });
