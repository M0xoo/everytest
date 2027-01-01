// What both projects here share. Each `*.config.js` is one of them; files that cannot be read are in those called `broken`.
const { defineConfig } = require('cypress');
const { appendFileSync } = require('node:fs');
const { basename, join } = require('node:path');
const { major } = require('../version');

/** Cypress 13 has one for React 18 and one for those before it. */
exports.reactMount = major < 14 && Number.parseInt(require('react/package.json').version, 10) >= 18 ? 'cypress/react18' : 'cypress/react';

/** `older.mjs` copies this folder for another version of React. */
const IS_COPY = basename(__dirname) !== 'components';

const own = (folder, mount, name) => ({
  alias: { '@parts': join(__dirname, folder), 'the-mount': mount },
  words: { __BUILT__: JSON.stringify('by the config'), __PROJECT__: JSON.stringify(name) },
});
const withVite = (plugin) => (folder, mount) => {
  const { alias, words } = own(folder, mount, IS_COPY ? basename(__dirname) : folder);
  return { bundler: 'vite', viteConfig: async () => ({ configFile: false, plugins: [(await import(plugin)).default()], resolve: { alias }, define: words }) };
};
const withWebpack = (rules, plugins = [], more = {}) => (folder, mount) => {
  const { DefinePlugin } = require('webpack');
  const { alias, words } = own(folder, mount, `${folder}-webpack`);
  const css = { test: /\.css$/, use: ['style-loader', { loader: 'css-loader', options: { modules: { auto: true, namedExport: false } } }] };
  return {
    bundler: 'webpack',
    webpackConfig: async () => ({ mode: 'development', resolve: { alias, extensions: ['.js', '.jsx', '.vue'] }, module: { rules: [css, ...rules] }, plugins: [new DefinePlugin(words), ...plugins], ...more }),
  };
};
exports.bundlers = { withVite, withWebpack, withServer: (plugin) => (folder, mount) => require('./server').devServer(plugin, own(folder, mount, `${folder}-server`)) };

const devServerOf = (framework, given) => (typeof given === 'function' ? given : { framework, ...given });

exports.project = (framework, bundled, mount, folder = framework) =>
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
      devServer: devServerOf(framework, bundled(folder, mount)),
      setupNodeEvents(on, config) {
        on('task', { facts: (entry) => (appendFileSync(process.env.FACTS, `${JSON.stringify(entry)}\n`), null) });
        return config;
      },
    },
  });
