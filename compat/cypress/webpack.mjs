// Serves tests of components with the webpack of the project.
import { existsSync, readFileSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire, SourceMap } from 'node:module';
import { dirname, extname, join, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { BASE, homeOf, importFrom, inSlashes, majorOf, MISSING, mountFor, OURS, packageOf, PAGE, withLoader } from './components.mjs';

/** As with Cypress: plugins ask for it by this name. */
const ENTRY = 'main';
const TYPES = { '.css': 'text/css', '.gif': 'image/gif', '.html': 'text/html', '.jpeg': 'image/jpeg', '.jpg': 'image/jpeg', '.js': 'text/javascript', '.json': 'application/json', '.map': 'application/json', '.mjs': 'text/javascript', '.png': 'image/png', '.svg': 'image/svg+xml', '.wasm': 'application/wasm', '.webp': 'image/webp' };
/** What of `devServer` only webpack-dev-server itself can do. */
const BEYOND = ['proxy', 'historyApiFallback', 'setupMiddlewares', 'onBeforeSetupMiddleware', 'onAfterSetupMiddleware', 'before', 'after'];
/** They make pages, or clean the folder that the page is not in here. */
const NOT_OURS = ['HtmlWebpackPlugin', 'CleanWebpackPlugin', 'PreloadPlugin'];

const configOf = async (root, { framework, webpackConfig }) => {
  let own = webpackConfig;
  if (!own && framework === 'create-react-app') {
    // It reads the variables of `.env` for the kind of build that it is asked for.
    process.env.NODE_ENV ??= 'development';
    process.env.BABEL_ENV ??= 'development';
    const scripts = createRequire(join(root, 'package.json'));
    own = scripts('react-scripts/config/webpack.config')('development');
  }
  if (!own) {
    const upwards = (folder) => {
      const found = ['ts', 'js', 'mjs', 'cjs', 'mts', 'cts'].map((end) => join(folder, `webpack.config.${end}`)).find(existsSync);
      return found || dirname(folder) === folder ? found : upwards(dirname(folder));
    };
    const path = upwards(root);
    if (!path) throw new Error(`the component tests of ${root} are bundled by webpack, and there is neither \`webpackConfig\` nor a webpack.config file`);
    own = await import(pathToFileURL(path).href);
  }
  while (own?.default) own = own.default;
  if (typeof own === 'function') own = await own({}, { mode: 'development' });
  if (Array.isArray(own)) throw new Error('component tests with several webpack configs in one are not supported yet');
  return own;
};

/** What webpack writes stays in memory. */
const memory = () => {
  const files = new Map();
  const missing = (path) => Object.assign(new Error(`no such file: ${path}`), { code: 'ENOENT' });
  return {
    files,
    mkdir: (_path, options, done = options) => done(null),
    stat: (path, done) => (files.has(path) ? done(null, { isFile: () => true, isDirectory: () => false, size: files.get(path).length }) : done(missing(path))),
    readFile: (path, done) => (files.has(path) ? done(null, files.get(path)) : done(missing(path))),
    writeFile: (path, content, done) => {
      files.set(path, Buffer.from(content));
      done(null);
    },
    unlink: (path, done) => done(files.delete(path) ? null : missing(path)),
  };
};

const mounts = (project) => {
  const alias = {};
  const externals = {};
  for (const name of ['cypress/react', 'cypress/react18', 'cypress/vue', ...MISSING]) {
    try {
      alias[`${name}$`] = mountFor(name, project);
    } catch ({ message }) {
      externals[name] = `var (() => { throw new Error(${JSON.stringify(message)}); })()`;
    }
  }
  return { alias, externals };
};

const typeOf = (path) => TYPES[extname(path)] ?? 'application/octet-stream';
const headersOf = (given, request, response) => {
  const said = typeof given === 'function' ? given(request, response) : given;
  return Array.isArray(said) ? said.map(({ key, value }) => [key, value]) : Object.entries(said ?? {});
};

/** The server that the project has installed, with its settings. What it would put together itself is empty. */
const theirServer = async ({ root, webpack, asked, folders, answer }) => {
  if (majorOf(root, 'webpack-dev-server') < 4) throw new Error('component tests with webpack-dev-server 3 and older are not supported yet');
  const { default: Server } = await importFrom(root, 'webpack-dev-server');
  const { https: _, http2: __, ipc: ___, ...kept } = asked;
  const server = new Server({
    ...kept,
    host: 'localhost',
    port: 0,
    server: 'http',
    allowedHosts: 'all',
    static: folders.length ? folders : false,
    client: false,
    hot: false,
    liveReload: false,
    webSocketServer: false,
    open: false,
    bonjour: false,
    watchFiles: [],
    setupMiddlewares: (middlewares, own) => [{ name: 'everytest', middleware: (request, response, next) => answer(request, response, () => next()) }, ...(asked.setupMiddlewares?.(middlewares, own) ?? middlewares)],
  }, webpack({ mode: 'none', context: root, entry: {}, stats: 'none', infrastructureLogging: { level: 'none' } }));
  await server.start();
  return { port: server.server.address().port, close: () => server.stop() };
};

/** For a project without one. Cypress brings its own there. */
const ourServer = async ({ asked, folders, answer }) => {
  const beyond = BEYOND.find((name) => asked[name]);
  if (beyond) throw new Error(`\`devServer.${beyond}\` in the webpack config needs webpack-dev-server, and the project has none: npm install --save-dev webpack-dev-server@5`);
  const server = createServer((request, response) =>
    answer(request, response, (pathname, send) => {
      for (const { directory, publicPath = '/' } of folders) {
        const base = [publicPath].flat().find((one) => pathname.startsWith(one));
        const file = base && join(directory, decodeURIComponent(pathname.slice(base.length)));
        if (file?.startsWith(join(directory, sep)) && statSync(file, { throwIfNoEntry: false })?.isFile()) return send(typeOf(file), readFileSync(file));
      }
      response.writeHead(404, { 'content-type': 'text/html; charset=utf-8' });
      response.end('<!DOCTYPE html><title>Error</title><pre>Cannot GET this path</pre>');
    }),
  );
  await new Promise((done, failed) => server.once('error', failed).listen(0, 'localhost', done));
  return {
    port: server.address().port,
    close: () => new Promise((done) => {
      server.closeAllConnections();
      server.close(done);
    }),
  };
};

export const serveWithWebpack = async (project, html) => {
  const { root, config, support } = project;
  const { default: webpack } = await importFrom(root, 'webpack');
  if (majorOf(root, 'webpack') !== 5) throw new Error('component tests with webpack 4 and older are not supported yet');
  const own = await configOf(root, config.devServer);
  const { alias, externals } = mounts(project);
  const vue = packageOf(root, 'vue');
  const wanted = new Set(support ? [support] : []);
  const folder = join(root, 'node_modules', '.everytest');
  const aliases = Array.isArray(own.resolve?.alias) ? [...own.resolve.alias, ...Object.entries(alias).map(([name, to]) => ({ name: name.slice(0, -1), alias: to, onlyModule: true }))] : { ...own.resolve?.alias, ...alias };
  const compiler = webpack({
    ...own,
    context: own.context ?? root,
    mode: own.mode ?? 'development',
    target: 'web',
    watch: false,
    devtool: 'source-map',
    devServer: undefined,
    entry: () => {
      const loads = [...wanted].map((file) => `${JSON.stringify(inSlashes(file))}: () => import(${JSON.stringify(file)})`);
      return { [ENTRY]: `data:text/javascript,${encodeURIComponent(`const files = { ${loads.join(', ')} }; window.__everytest_import = (file) => files[decodeURI(file)]();`)}` };
    },
    output: { path: folder, publicPath: BASE, filename: '[name].js', chunkFilename: '[id].js', devtoolModuleFilenameTemplate: '[absolute-resource-path]' },
    externals: [externals, ...[own.externals ?? []].flat()],
    resolve: { ...own.resolve, alias: aliases },
    module: {
      ...own.module,
      rules: [
        ...(own.module?.rules ?? []),
        // What our `mount` imports is the project's. Parts of Vue may be installed next to it alone.
        { include: OURS, resolve: { modules: ['node_modules', join(homeOf(root), 'node_modules'), ...(vue ? [join(dirname(vue), 'node_modules'), dirname(dirname(vue))] : [])] } },
        ...(config.modifyObstructiveCode === false ? [] : [{ enforce: 'post', test: /\.([cm]?[jt]sx?|vue|svelte)$/, exclude: [/[/\\]node_modules[/\\]/, OURS], loader: fileURLToPath(new URL('webpack-loader.mjs', import.meta.url)) }]),
      ],
    },
    optimization: { ...own.optimization, minimize: false, splitChunks: false, runtimeChunk: false, emitOnErrors: true },
    plugins: (own.plugins ?? []).filter((plugin) => !NOT_OURS.includes(plugin?.constructor.name)),
  });
  const output = memory();
  compiler.outputFileSystem = output;
  const maps = new Map();
  let built = Promise.resolve();
  const made = (address) => output.files.get(join(folder, ...address.split('/')));

  const asked = own.devServer && typeof own.devServer === 'object' ? own.devServer : {};
  const folders = asked.static === false ? [] : [asked.static ?? true].flat().map((one) => {
    const { directory = 'public', ...others } = typeof one === 'string' ? { directory: one } : Object(one);
    return { ...others, directory: resolve(root, directory), watch: false };
  });
  /** Answers what is asked of the tests. All else is for `next`. */
  const answer = (request, response, next) => {
    const { pathname } = new URL(request.url, 'http://localhost');
    const send = (type, content) => {
      for (const [name, value] of headersOf(asked.headers, request, response)) response.setHeader(name, value);
      response.writeHead(200, { 'content-type': type, 'cache-control': 'no-store' });
      response.end(content);
    };
    if (pathname === PAGE) return send('text/html; charset=utf-8', withLoader(readFileSync(html, 'utf8'), `<script src="${BASE}${ENTRY}.js"></script>`, '</head>'));
    const content = pathname.startsWith(BASE) && made(decodeURIComponent(pathname.slice(BASE.length)));
    return content ? send(typeOf(pathname), content) : next(pathname, send);
  };
  const server = await (packageOf(root, 'webpack-dev-server') ? theirServer : ourServer)({ root, webpack, asked, folders, answer });

  return {
    origin: `http://localhost:${server.port}`,
    given: { page: PAGE, files: '', hasNode: false, support: support && encodeURI(inSlashes(support)) },
    base: BASE.slice(0, -1),
    /** Puts together what these files need, next to what is there. */
    async add(files) {
      const added = files.filter((file) => !wanted.has(file));
      if (!added.length) return built;
      for (const file of added) wanted.add(file);
      maps.clear();
      built = built.then(() => new Promise((done, failed) => compiler.run((error) => (error ? failed(error) : done()))));
      await built;
    },
    placeOf(stack) {
      for (const [, address, line, column] of String(stack ?? '').matchAll(/\/__cypress\/src\/([^\s?()]+?):(\d+):(\d+)/g)) {
        if (!maps.has(address)) {
          const text = made(`${decodeURIComponent(address)}.map`);
          maps.set(address, text ? new SourceMap(JSON.parse(text)) : null);
        }
        const { originalSource, originalLine, originalColumn } = maps.get(address)?.findEntry(Number(line) - 1, Number(column) - 1) ?? {};
        const file = originalSource && inSlashes(resolve(root, originalSource.replace(/\?.*$/, '')));
        if (!file || file.includes('/node_modules/') || file.startsWith(inSlashes(OURS)) || !existsSync(file)) continue;
        return { file, line: originalLine + 1, column: originalColumn + 1 };
      }
      return null;
    },
    why: () => null,
    async close() {
      await server.close();
      await new Promise((done) => compiler.close(done));
    },
  };
};
