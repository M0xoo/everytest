// Serves tests of components with the webpack of the project.
import { existsSync, readFileSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { SourceMap } from 'node:module';
import { dirname, extname, join, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { BASE, homeOf, importFrom, inSlashes, majorOf, MISSING, mountFor, OURS, packageOf, PAGE, withLoader } from './components.mjs';

const ENTRY = 'everytest';
const TYPES = { '.css': 'text/css', '.gif': 'image/gif', '.html': 'text/html', '.jpeg': 'image/jpeg', '.jpg': 'image/jpeg', '.js': 'text/javascript', '.json': 'application/json', '.map': 'application/json', '.mjs': 'text/javascript', '.png': 'image/png', '.svg': 'image/svg+xml', '.wasm': 'application/wasm', '.webp': 'image/webp' };
/** They make pages, or clean the folder that the page is not in here. */
const NOT_OURS = ['HtmlWebpackPlugin', 'CleanWebpackPlugin', 'PreloadPlugin'];

const configOf = async (root, given) => {
  let own = given;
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

export const serveWithWebpack = async (project, html) => {
  const { root, config, support } = project;
  const { default: webpack } = await importFrom(root, 'webpack');
  if (majorOf(root, 'webpack') !== 5) throw new Error('component tests with webpack 4 and older are not supported yet');
  const own = await configOf(root, config.devServer.webpackConfig);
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

  const server = createServer((request, response) => {
    const { pathname } = new URL(request.url, 'http://localhost');
    const send = (status, type, content) => {
      response.writeHead(status, { 'content-type': type, 'cache-control': 'no-store' });
      response.end(content);
    };
    if (pathname === PAGE) return send(200, 'text/html; charset=utf-8', withLoader(readFileSync(html, 'utf8'), `<script src="${BASE}${ENTRY}.js"></script>`, '</head>'));
    const content = pathname.startsWith(BASE) && made(decodeURIComponent(pathname.slice(BASE.length)));
    if (content) return send(200, TYPES[extname(pathname)] ?? 'application/octet-stream', content);
    const open = join(root, 'public', decodeURIComponent(pathname));
    if (open.startsWith(join(root, 'public', sep)) && statSync(open, { throwIfNoEntry: false })?.isFile()) return send(200, TYPES[extname(open)] ?? 'application/octet-stream', readFileSync(open));
    send(404, 'text/html; charset=utf-8', '<!DOCTYPE html><title>Error</title><pre>Cannot GET this path</pre>');
  });
  await new Promise((done, failed) => server.once('error', failed).listen(0, 'localhost', done));

  return {
    origin: `http://localhost:${server.address().port}`,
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
    close: () => new Promise((done) => {
      server.closeAllConnections();
      server.close(() => compiler.close(done));
    }),
  };
};
