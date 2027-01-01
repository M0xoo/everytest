// Puts together what the bundler has written: modules, and those of Node that a browser can stand in for.

const nothingIn = () => ({});
const pathModule = () => {
  const normalize = (path) => {
    const isWhole = path.startsWith('/');
    const parts = [];
    for (const part of path.split('/')) {
      if (part === '..' && parts.length && parts.at(-1) !== '..') parts.pop();
      else if (part && part !== '.' && !(part === '..' && isWhole)) parts.push(part);
    }
    return `${isWhole ? '/' : ''}${parts.join('/')}${path.endsWith('/') && parts.length ? '/' : ''}` || '.';
  };
  const basename = (path, end = '') => {
    const name = path.replace(/\/+$/, '').split('/').at(-1);
    return end && name.endsWith(end) && name !== end ? name.slice(0, -end.length) : name;
  };
  const extname = (path) => /[^.](\.[^.]*)$/.exec(basename(path))?.[1] ?? '';
  const dirname = (path) => path.replace(/\/+$/, '').replace(/\/?[^/]*$/, '') || (path.startsWith('/') ? '/' : '.');
  const resolve = (...parts) => normalize(['/', ...parts].reduce((whole, part) => (part.startsWith('/') ? part : `${whole}/${part}`))).replace(/(.)\/$/, '$1');
  const path = {
    sep: '/', delimiter: ':', normalize, basename, extname, dirname, resolve,
    join: (...parts) => normalize(parts.filter(Boolean).join('/') || '.'),
    isAbsolute: (one) => one.startsWith('/'),
    relative(from, to) {
      const [here, there] = [from, to].map((one) => resolve(one).split('/').filter(Boolean));
      let same = 0;
      while (same < here.length && here[same] === there[same]) same++;
      return [...here.slice(same).map(() => '..'), ...there.slice(same)].join('/');
    },
    parse: (one) => ({ root: one.startsWith('/') ? '/' : '', dir: dirname(one), base: basename(one), ext: extname(one), name: basename(one, extname(one)) }),
    format: ({ dir, root: top = '', base, name = '', ext = '' }) => `${dir ? `${dir}/` : top}${base ?? name + ext}`,
  };
  path.posix = path;
  return path;
};
const processLike = {
  env: { NODE_ENV: 'development' }, argv: [], version: '', versions: {}, platform: 'browser', browser: true, title: 'browser', pid: 1,
  cwd: () => '/', nextTick: (fn, ...given) => queueMicrotask(() => fn(...given)), on: () => processLike, once: () => processLike, off: () => processLike, emit: () => false, hrtime: Object.assign(() => [Math.floor(pristine.now() / 1000), (pristine.now() % 1000) * 1e6], { bigint: () => BigInt(Math.round(pristine.now() * 1e6)) }),
};
const BUILT_IN = {
  path: pathModule,
  buffer: () => bufferLibrary,
  process: () => processLike,
  os: () => ({ EOL: '\n', platform: () => 'browser', type: () => 'Browser', homedir: () => '/', tmpdir: () => '/tmp', hostname: () => location.hostname, cpus: () => [], endianness: () => 'LE' }),
};
const EMPTY = ['assert', 'child_process', 'cluster', 'console', 'constants', 'crypto', 'dgram', 'dns', 'domain', 'events', 'fs', 'fs/promises', 'http', 'http2', 'https', 'inspector', 'module', 'net', 'perf_hooks', 'punycode', 'querystring', 'readline', 'repl', 'stream', 'string_decoder', 'sys', 'timers', 'tls', 'tty', 'url', 'util', 'v8', 'vm', 'worker_threads', 'zlib'];
const builtIn = new Map();

/** What `import` sees of a module that is none of the new kind. */
const spaces = new WeakMap();
const spaceOf = (exports) => {
  if (exports && (typeof exports === 'object' || typeof exports === 'function')) {
    if (exports.__esModule) return exports;
    if (!spaces.has(exports)) {
      spaces.set(exports, new Proxy(Object.create(null), {
        get: (_, name) => (name === 'default' ? exports : exports[name]),
        has: (_, name) => name === 'default' || name in Object(exports),
        ownKeys: () => [...new Set(['default', ...Object.keys(exports)])],
        getOwnPropertyDescriptor: (_, name) => ({ value: name === 'default' ? exports : exports[name], enumerable: true, configurable: true }),
      }));
    }
    return spaces.get(exports);
  }
  return { default: exports };
};

window.__everytest_load = (modules, entry) => {
  const loaded = new Map();
  const load = (id) => {
    if (loaded.has(id)) return loaded.get(id).exports;
    const [{ file, esm, imports }, run] = modules[id];
    const module = { exports: {}, id: file, filename: file, loaded: false, children: [], hot: undefined };
    loaded.set(id, module);
    const find = (asked) => {
      if (asked in imports) return imports[asked] === false ? {} : load(imports[asked]);
      const name = asked.replace(/^node:/, '');
      if (name in BUILT_IN || EMPTY.includes(name)) {
        if (!builtIn.has(name)) builtIn.set(name, (BUILT_IN[name] ?? nothingIn)());
        return builtIn.get(name);
      }
      throw Object.assign(new Error(`Cannot find module '${asked}'\n\nIt is imported in ${file}`), { code: 'MODULE_NOT_FOUND' });
    };
    const require = Object.assign((asked) => find(asked), { resolve: (asked) => modules[imports[asked]]?.[0].file ?? asked, cache: {} });
    const { exports } = module;
    if (esm) {
      Object.defineProperty(exports, '__esModule', { value: true });
      Object.defineProperty(exports, Symbol.toStringTag, { value: 'Module' });
    }
    const importing = (asked) => spaceOf(find(asked));
    const exportAll = (space) => {
      if (!space || typeof space !== 'object') return;
      for (const name of Reflect.ownKeys(space)) {
        if (name === 'default' || name === '__esModule' || typeof name === 'symbol' || name in exports) continue;
        Object.defineProperty(exports, name, { enumerable: true, configurable: true, get: () => space[name] });
      }
    };
    const directory = file.replace(/\/[^/]*$/, '');
    run.call(esm ? undefined : exports, module, exports, require, file, directory, processLike, bufferLibrary.Buffer, window, exports, importing, async (asked) => importing(asked), exportAll, { url: `file://${file}`, env: {}, resolve: (asked) => asked });
    module.loaded = true;
    return module.exports;
  };
  return load(entry);
};
