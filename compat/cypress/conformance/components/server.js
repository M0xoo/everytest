// A server of the project's own, as Cypress's documentation describes it: it gives out the page, and a script there loads the test file.
const { appendFileSync, readFileSync } = require('node:fs');
const { join, relative } = require('node:path');

const note = (title, facts) => appendFileSync(process.env.FACTS, `${JSON.stringify({ title, facts })}\n`);
const inSlashes = (path) => path.replaceAll('\\', '/');

const script = `
const Cypress = (window.Cypress = parent.Cypress);
const route = Cypress.config('devServerPublicPathRoute');
const loads = [];
const support = Cypress.config('supportFile');
if (support) loads.push(() => import(/* @vite-ignore */ route + support.replace(Cypress.config('projectRoot'), '')));
loads.push(() => import(/* @vite-ignore */ route + '/' + Cypress.spec.relative));
Cypress.onSpecWindow(window, loads);
Cypress.action('app:window:before:load', window);
`;

exports.devServer = (plugin, { alias, words }) => async (given) => {
  const { specs, cypressConfig, devServerEvents } = given;
  const shorter = (value) => (typeof value === 'string' ? inSlashes(value).replace(/^.*\/components(?=\/|$)/, '') : value);
  note('what a server is given', [
    ['given', Object.keys(given).sort()],
    ['specs', specs.map((spec) => Object.fromEntries(Object.entries(spec).map(([name, value]) => [name, shorter(value)])))],
    ['config', Object.fromEntries(['devServerPublicPathRoute', 'indexHtmlFile', 'supportFile', 'projectRoot', 'repoRoot', 'testingType', 'specPattern', 'baseUrl', 'port', 'isTextTerminal', 'version'].map((name) => [name, name === 'port' ? typeof cypressConfig[name] : name === 'version' ? /^\d+\./.test(cypressConfig[name]) : shorter(cypressConfig[name]) ?? null]))],
    ['events', [typeof devServerEvents?.on, typeof devServerEvents?.emit]],
  ]);
  const { createServer } = await import('vite');
  const route = cypressConfig.devServerPublicPathRoute;
  const asked = [];
  const page = {
    name: 'page',
    configureServer(server) {
      server.middlewares.use(async (request, response, next) => {
        const { pathname, search } = new URL(request.url, 'http://localhost');
        if (pathname !== `${route}/index.html`) return next();
        asked.push([request.method, pathname + search, Object.keys(request.headers).filter((name) => /cypress/i.test(name))]);
        const html = readFileSync(join(__dirname, cypressConfig.indexHtmlFile), 'utf8').replace('</head>', `<script type="module">${script}</script></head>`);
        response.setHeader('content-type', 'text/html');
        response.end(await server.transformIndexHtml(request.url, html));
      });
    },
  };
  const files = [...specs.map(({ absolute }) => relative(__dirname, absolute)), 'support/component.js'].map(inSlashes);
  const server = await createServer({
    configFile: false,
    root: __dirname,
    base: `${route}/`,
    cacheDir: '../node_modules/.vite/own',
    logLevel: 'silent',
    server: { port: 4610, hmr: false, watch: null, fs: { allow: [join(__dirname, '..')] } },
    optimizeDeps: { entries: files },
    plugins: [(await import(plugin)).default(), page],
    resolve: { alias },
    define: words,
  });
  await server.listen();
  devServerEvents.emit('dev-server:compile:success', { specFile: undefined });
  return {
    port: server.config.server.port,
    close: (done) => {
      note('what a server is asked', asked);
      server.close().then(() => done?.());
    },
  };
};
