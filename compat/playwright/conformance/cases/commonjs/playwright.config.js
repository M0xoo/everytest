const { defineConfig, devices } = require('@playwright/test');
const { address } = require('./settings');

module.exports = defineConfig({
  webServer: { command: 'node server.js', url: address },
  use: { ...devices['Desktop Chrome'], baseURL: address },
});
