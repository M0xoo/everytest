// Serves tests of components with the bundler of the project: it alone knows what their files mean.
import { existsSync, readFileSync, statSync } from 'node:fs';
import { createRequire, SourceMap } from 'node:module';
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { stripVTControlCharacters } from 'node:util';
import { settledText } from './browser.mjs';

export const BASE = '/__cypress/src/';
/** Before the path of a file. One of Windows does not begin with a slash. */
const FILES = `${BASE}@fs${sep === '/' ? '' : '/'}`;
export const PAGE = '/__cypress/iframes/index.html';
export const OURS = fileURLToPath(new URL('.', import.meta.url)).replace(/[/\\]$/, '');
const MOUNTS = join(OURS, 'mount');
export const inSlashes = (path) => path.replaceAll(sep, '/');

/** A package as the project has it, by its entry for `import`. */
export const importFrom = async (root, name) => {
  const found = packageOf(root, name);
  if (!found) throw new Error(`the component tests of ${root} are bundled by ${name}, and it is not installed there`);
  let entry = JSON.parse(readFileSync(found, 'utf8')).exports?.['.'];
  while (entry && typeof entry === 'object') entry = entry.import ?? entry.node ?? entry.default;
  return import(pathToFileURL(entry ? join(dirname(found), entry) : createRequire(found).resolve(name)).href);
};
export const packageOf = (root, name) => {
  try {
    return createRequire(join(root, 'package.json')).resolve(`${name}/package.json`);
  } catch {
    return null;
  }
};
export const majorOf = (root, name) => {
  const found = packageOf(root, name);
  return found && Number.parseInt(JSON.parse(readFileSync(found, 'utf8')).version, 10);
};

const FRAMEWORKS = ['react', 'vue', 'next', 'create-react-app'];
export const MISSING = ['cypress/vue2', 'cypress/angular', 'cypress/angular-signals', 'cypress/angular-zoneless', 'cypress/svelte'];
/** What stands for `cypress/react` and its like. The names in it differ between versions of Cypress. */
export const mountFor = (name, { root, major }) => {
  if (MISSING.includes(name)) throw new Error(`component tests with \`${name}\` are not supported yet`);
  if (name === 'cypress/vue') return inSlashes(join(MOUNTS, major < 14 ? 'vue-13.js' : 'vue-14.js'));
  if (name !== 'cypress/react' && name !== 'cypress/react18') return null;
  if (major < 14) return inSlashes(join(MOUNTS, name === 'cypress/react' ? 'react-17.js' : 'react-13.js'));
  if ((majorOf(root, 'react-dom') ?? 18) < 18) throw new Error(`\`cypress/react\` of Cypress ${major} needs React 18 or newer`);
  return inSlashes(join(MOUNTS, 'react-14.js'));
};

/** The folder with the packages that the project uses, which may be around it. */
export const homeOf = (folder) => (existsSync(join(folder, 'node_modules')) || dirname(folder) === folder ? folder : homeOf(dirname(folder)));

/** The page of the project, with what loads the files of a test into it. */
export const withLoader = (page, loader, before = '</body>') => {
  const end = page.lastIndexOf(before);
  return end < 0 ? page + loader : page.slice(0, end) + loader + page.slice(end);
};

/** Code without the lines that React's elements were written on. */
const withoutPlaces = (code) => code.replace(/\b(lineNumber|columnNumber): \d+/g, '$1').replace(/^\/\/# sourceMappingURL=.*$/gm, '');
/** What has changed in the code of a test file. */
export const compared = (old, now) => {
  const without = (code, test) => withoutPlaces(code).replace(withoutPlaces(test), '');
  return { isSame: withoutPlaces(old) === withoutPlaces(now), isElsewhereSame: (read) => without(old, read.before) === without(now, read.now) };
};

const ours = (project, files, vite) => {
  const { root, config } = project;
  const html = resolve(root, config.indexHtmlFile);
  const home = homeOf(root);
  return {
    name: 'everytest',
    enforce: 'pre',
    config: () => ({
      base: BASE,
      root,
      cacheDir: join(home, 'node_modules/.vite', `everytest-${process.env.TEST_PARALLEL_INDEX ?? 0}`),
      clearScreen: false,
      server: { port: 0, strictPort: false, open: false, hmr: false, watch: null, fs: { allow: [root, home, vite.searchForWorkspaceRoot(root), OURS] } },
      // All that the tests import is made ready before the first of them, as the page cannot be loaded again in between.
      optimizeDeps: { entries: files.map((file) => inSlashes(relative(root, file))) },
    }),
    async resolveId(name, from, options) {
      const mount = mountFor(name, project);
      if (mount) return mount;
      if (!from || !inSlashes(from).startsWith(inSlashes(OURS)) || /^[./]/.test(name)) return null;
      // Parts of Vue may be installed next to it alone.
      const vue = name.startsWith('@vue/') && packageOf(root, 'vue');
      return this.resolve(name, vue || join(root, 'index.html'), { ...options, skipSelf: true });
    },
    /** The page is in a frame here, and takes itself for the outermost one. */
    transform(code, id) {
      if (config.modifyObstructiveCode === false || id.includes('/node_modules/') || !/\b(top|parent)\b/.test(code)) return null;
      const settled = settledText(code);
      return settled === code ? null : { code: settled, map: null };
    },
    configureServer(server) {
      server.middlewares.use(async (request, response, next) => {
        const url = new URL(request.url, 'http://localhost');
        if (url.pathname !== PAGE) return next();
        try {
          const page = await server.transformIndexHtml(BASE, readFileSync(html, 'utf8'));
          response.setHeader('content-type', 'text/html; charset=utf-8');
          response.end(withLoader(page, '<script>window.__everytest_import = (address) => import(address);</script>'));
        } catch (error) {
          next(error);
        }
      });
    },
  };
};

/** Starts the server for all test files of the project. */
export const serveComponents = async (project, files, specs) => {
  const { root, config, support } = project;
  const { devServer } = config;
  if (typeof devServer === 'function') return (await import('./server.mjs')).serveWithTheirs(project, specs);
  const { framework, bundler, viteConfig } = devServer ?? {};
  if (framework === 'create-react-app' && project.major > 13) throw new Error(`Cypress ${project.major} has no \`create-react-app\` any more: give \`react\` and a \`webpackConfig\``);
  if (!FRAMEWORKS.includes(framework)) throw new Error(`component tests with ${framework ?? 'no framework'} are not supported yet, only with React, Next.js and Vue`);
  if (bundler !== 'vite' && bundler !== 'webpack') throw new Error(`component tests with ${bundler ?? 'no bundler'} are not supported yet, only with Vite and webpack`);
  if (framework === 'next' && bundler !== 'webpack') throw new Error('component tests of Next.js need `bundler: \'webpack\'`, as with Cypress');
  const html = resolve(root, config.indexHtmlFile);
  if (!existsSync(html)) throw new Error(`component tests need the page ${relative(root, html)}, and it is not there`);
  if (bundler === 'webpack') return (await import('./webpack.mjs')).serveWithWebpack(project, html);
  const vite = await importFrom(root, 'vite');
  const own = typeof viteConfig === 'function' ? await viteConfig() : viteConfig;
  const faults = [];
  const note = (text) => void faults.push(stripVTControlCharacters(text));
  const logger = { ...vite.createLogger('silent'), error: note };
  const plugin = ours(project, [...(support ? [support] : []), ...files], vite);
  const server = await vite.createServer({ configFile: own ? false : undefined, ...own, root, customLogger: logger, plugins: [plugin, ...[own?.plugins ?? []].flat()] });
  await server.listen();
  const { port } = server.httpServer.address();
  const graph = server.environments?.client?.moduleGraph ?? server.moduleGraph;
  const maps = new WeakMap();
  const began = Date.now();
  const moduleOf = (file) => [...(graph.getModulesByFile(inSlashes(file)) ?? [])].find(({ transformResult }) => transformResult);
  /** What the tests of a file are made of, without packages. */
  const partsOf = (file) => {
    const parts = new Set();
    const open = [file, ...(support ? [support] : [])].map(moduleOf);
    for (const one of open) {
      if (!one || parts.has(one) || one.file?.includes('/node_modules/')) continue;
      parts.add(one);
      open.push(...one.importedModules);
    }
    return [...new Set([...parts].map((one) => one.file))].filter((path) => path && isAbsolute(path) && path !== inSlashes(file) && !path.startsWith(inSlashes(OURS)));
  };
  const hasChanged = (path) => (statSync(path, { throwIfNoEntry: false })?.mtimeMs ?? Infinity) > began;
  let times = 0;
  return {
    origin: `http://localhost:${port}`,
    given: { page: PAGE, files: FILES, hasNode: true, support: support && `${FILES}${encodeURI(inSlashes(support))}` },
    base: BASE.slice(0, -1),
    /** Vite reads a file when the page asks for it. */
    add: async () => {},
    /** Makes a test file anew, for a page that keeps all else. */
    async again(file) {
      const other = [...(server.config.configFileDependencies ?? []), ...partsOf(file)].find(hasChanged);
      if (other) return { problem: `${relative(root, other)} changed` };
      const old = moduleOf(file) ?? [...(graph.getModulesByFile(inSlashes(file)) ?? [])][0];
      if (!old) return { problem: 'the test file was not read before' };
      const code = old.transformResult?.code ?? '';
      graph.invalidateModule(old);
      let made;
      try {
        made = await server.transformRequest(old.url);
      } catch (error) {
        return { error: new Error(stripVTControlCharacters(error.message)) };
      }
      return { ...compared(code, made.code), address: [`${FILES}${encodeURI(inSlashes(file))}?t=${Date.now() + times++}`] };
    },
    /** Where in the project something in a stack was written. */
    placeOf(stack) {
      for (const [, address, line, column] of String(stack ?? '').matchAll(/\/__cypress\/src\/([^\s?()]+?)(?:\?[^\s:()]*)?:(\d+):(\d+)/g)) {
        const local = decodeURI(address);
        const file = `${BASE}${local}`.startsWith(FILES) ? `${BASE}${local}`.slice(FILES.length) : inSlashes(join(root, local));
        if (file.includes('/node_modules/') || file.startsWith(inSlashes(OURS))) continue;
        const made = [...(graph.getModulesByFile(file) ?? [])].map(({ transformResult }) => transformResult).find(Boolean);
        if (!made) continue;
        // Without a map the lines are where they were.
        if (!made.map?.mappings) return { file, line: Number(line), column: Number(column) };
        if (!maps.has(made)) maps.set(made, new SourceMap(made.map));
        const entry = maps.get(made).findEntry(Number(line) - 1, Number(column) - 1);
        if (entry.originalLine !== undefined) return { file, line: entry.originalLine + 1, column: entry.originalColumn + 1 };
      }
      return null;
    },
    /** What the bundler had against a file that the page could not load. */
    why: () => faults.findLast((text) => /Internal server error/.test(text))?.replace(/^.*Internal server error: /s, '').split(/\n\s+at /)[0].trim() ?? null,
    close: () => server.close(),
  };
};
