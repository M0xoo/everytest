export const config = {
  runner: 'local',
  specs: ['./test/*.test.js'],
  baseUrl: 'http://127.0.0.1:4199',
  logLevel: 'error',
  capabilities: [{
    browserName: 'chrome',
    'goog:chromeOptions': { binary: process.env.BROWSER, args: ['headless', 'no-sandbox', 'window-size=1280,720'] },
    'wdio:chromedriverOptions': { binary: process.env.CHROMEDRIVER_PATH },
  }],
  framework: 'mocha',
  mochaOpts: { timeout: 30_000 },
  reporters: [['junit', { outputDir: process.env.REPORT, outputFileFormat: ({ cid }) => `${cid}.xml` }]],
};
