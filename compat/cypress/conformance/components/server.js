// A server of the project's own, as Cypress's documentation describes it: it gives out the page, and a script there loads the test file.
const { appendFileSync, readFileSync } = require('node:fs');
const { join, relative } = require('node:path');

const V = process.env.VARIANT;
const note = (title, facts) => appendFileSync(process.env.FACTS, `${JSON.stringify({ title, facts })}\n`);
const inSlashes = (path) => path.replaceAll('\\', '/');

const script = `
const Cypress = (window.Cypress = parent.Cypress);
const route = Cypress.config('devServerPublicPathRoute');
const loads = [];
const support = Cypress.config('supportFile');
if (support) loads.push(() => import(/* @vite-ignore */ route + support.replace(Cypress.config('projectRoot'), '')));
loads.push(() => import(/* @vite-ignore */ route + '/' + Cypress.spec.relative));
const objects = ${V === 'objects'};
fetch('/told/' + [typeof Cypress.onSpecWindow, typeof Cypress.action, loads.length].join('-'));
Cypress.onSpecWindow(window, objects ? loads.map((load) => ({ load, absolute: '', relative: '', relativeUrl: '' })) : loads);
Cypress.action('app:window:before:load', window);
`;

exports.devServer = (plugin, { alias, words }) => async (given) => {
  const { specs, cypressConfig, devServerEvents } = given;
  const root = cypressConfig.projectRoot;
  const shorter = (value) => (typeof value === 'string' ? inSlashes(value).replace(/^.*\/components(?=\/|$)/, '') : value);
  note('what a server is given', [
    ['given', Object.keys(given).sort()],
    ['specs', specs.map((spec) => Object.fromEntries(Object.entries(spec).map(([name, value]) => [name, shorter(value)])))],
    ['config', Object.fromEntries(['devServerPublicPathRoute', 'indexHtmlFile', 'supportFile', 'projectRoot', 'testingType', 'specPattern', 'baseUrl', 'port', 'isTextTerminal', 'version'].map((name) => [name, name === 'port' ? typeof cypressConfig[name] : name === 'version' ? /^\d+\./.test(cypressConfig[name]) : shorter(cypressConfig[name]) ?? null]))],
    ['repo', root.startsWith(cypressConfig.repoRoot)],
    ['events', [typeof devServerEvents?.on, typeof devServerEvents?.emit]],
  ]);
  if (V === 'plain') {
    const plain = require('node:http').createServer((request, response) => { console.log('ASKED', request.url); response.end('<p>here</p>'); });
    await new Promise((done) => plain.listen(4610, '127.0.0.1', done));
    console.log('LISTENS plain');
    return { port: 4610, close: (done) => plain.close(done) };
  }
  const { createServer } = await import('vite');
  const route = cypressConfig.devServerPublicPathRoute;
  const page = {
    name: 'page',
    configureServer(server) {
      server.middlewares.use(async (request, response, next) => {
        const { pathname } = new URL(request.url, 'http://localhost');
        if (!/node_modules|@/.test(pathname)) console.log('ASKED', request.method, request.url, JSON.stringify(Object.fromEntries(Object.entries(request.headers).filter(([name]) => /cypress/i.test(name)))));
        if (pathname !== `${route}/index.html`) return next();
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
    server: { port: 4610, ...(V === 'four' && { host: '127.0.0.1' }), ...(V === 'all' && { host: true }), hmr: false, watch: null, fs: { allow: [join(__dirname, '..')] } },
    optimizeDeps: { entries: files },
    plugins: [(await import(plugin)).default(), page],
    resolve: { alias },
    define: words,
  });
  await server.listen();
  console.log('LISTENS', JSON.stringify(server.httpServer.address()), V, process.version);
  if (V !== 'silent') devServerEvents.emit('dev-server:compile:success', V === 'bare' ? undefined : { specFile: undefined });
  if (V === 'later') setTimeout(() => devServerEvents.emit('dev-server:compile:success'), 3000);
  return {
    port: server.httpServer.address().port,
    close: (done) => server.close().then(() => done?.()),
  };
};
