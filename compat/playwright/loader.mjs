// Lets Node run test files as they are: TypeScript, extensionless imports, path aliases, and
// `@playwright/test` answered by us.
import { existsSync, readFileSync, statSync } from 'node:fs';
import { registerHooks, stripTypeScriptTypes } from 'node:module';
import { dirname, join, resolve as resolvePath } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const API = new URL('./index.mjs', import.meta.url).href;
const PROVIDED = new Set(['@playwright/test', 'playwright/test', '@playwright/test/reporter']);
const TYPESCRIPT = /\.[cm]?tsx?$/;
const EXTENSIONS = ['.ts', '.tsx', '.mts', '.cts', '.js', '.mjs', '.cjs', '.jsx', '.json'];

const isFile = (path) => statSync(path, { throwIfNoEntry: false })?.isFile() ?? false;

/** The file an import means, by the rules bundlers and TypeScript share. */
function findFile(path) {
  if (isFile(path)) return path;
  const written = path.replace(/\.([cm]?)js(x?)$/, '.$1ts$2');
  if (written !== path && isFile(written)) return written;
  for (const extension of EXTENSIONS) if (isFile(path + extension)) return path + extension;
  for (const extension of EXTENSIONS) if (isFile(join(path, `index${extension}`))) return join(path, `index${extension}`);
  return null;
}

/** The files of the project that are in use, as they were when they were loaded. */
export const loaded = new Map();

const aliasCache = new Map();

/** `compilerOptions.paths` of the nearest tsconfig. */
function aliasesFor(directory) {
  if (aliasCache.has(directory)) return aliasCache.get(directory);
  const file = join(directory, 'tsconfig.json');
  const parent = dirname(directory);
  const aliases = existsSync(file) ? readAliases(file) : parent === directory ? [] : aliasesFor(parent);
  aliasCache.set(directory, aliases);
  return aliases;
}

function readAliases(file) {
  const text = readFileSync(file, 'utf8').replace(/("(?:[^"\\]|\\.)*")|\/\/[^\n]*|\/\*[\s\S]*?\*\//g, '$1').replace(/,(\s*[}\]])/g, '$1');
  let config;
  try {
    config = JSON.parse(text);
  } catch {
    return [];
  }
  const { paths, baseUrl } = config.compilerOptions ?? {};
  if (!paths) {
    const base = typeof config.extends === 'string' && config.extends.startsWith('.') ? findFile(resolvePath(dirname(file), config.extends)) : null;
    return base ? readAliases(base) : [];
  }
  const root = resolvePath(dirname(file), baseUrl ?? '.');
  return Object.entries(paths).map(([alias, targets]) => {
    const [prefix, suffix] = alias.split('*');
    return { prefix, suffix, targets: targets.map((target) => resolvePath(root, target)) };
  });
}

function resolveAlias(specifier, directory) {
  for (const { prefix, suffix, targets } of aliasesFor(directory)) {
    const wildcard = suffix !== undefined;
    if (wildcard ? !(specifier.startsWith(prefix) && specifier.endsWith(suffix)) : specifier !== prefix) continue;
    const middle = wildcard ? specifier.slice(prefix.length, specifier.length - suffix.length) : '';
    for (const target of targets) {
      const found = findFile(target.replace('*', middle));
      if (found) return found;
    }
  }
  return null;
}

function resolve(specifier, context, next) {
  if (PROVIDED.has(specifier)) return { url: API, format: 'module', shortCircuit: true };
  const importer = context.parentURL?.startsWith('file:') ? fileURLToPath(context.parentURL) : null;
  if (importer && !importer.includes('/node_modules/') && !specifier.startsWith('node:')) {
    const directory = dirname(importer);
    const found = /^\.{0,2}\//.test(specifier) ? findFile(resolvePath(directory, specifier)) : resolveAlias(specifier, directory);
    // `require` knows files by their path, `import` by their address.
    const isRequired = context.conditions?.includes('require');
    if (found) return { ...next(isRequired ? found : pathToFileURL(found).href, context), shortCircuit: true };
  }
  return next(specifier, context);
}

/** Removes types, keeping every line and column where it was. */
function compile(source) {
  try {
    return stripTypeScriptTypes(source);
  } catch (error) {
    if (error.code !== 'ERR_UNSUPPORTED_TYPESCRIPT_SYNTAX') throw error;
    return stripTypeScriptTypes(source, { mode: 'transform', sourceMap: true });
  }
}

/** The code of a file without its types, whether or not every import is used. */
export const toJavaScript = (path, source) => (TYPESCRIPT.test(path) ? compile(source) : source);

const blank = (text) => text.replace(/[^\n]/g, ' ');

/** Drops imported names nothing uses: they were types, which do not exist at run time. */
function dropTypeImports(code) {
  const statement = /^import\s+(?:([\w$]+)\s*,\s*)?\{([^}]*)\}\s*from\s*(['"][^'"]+['"])/gm;
  const body = code.replace(/^import\s[^;]*?from\s*['"][^'"]+['"]/gm, '');
  return code.replace(statement, (whole, _default, names) => {
    const kept = names.replace(/([\w$]+)(?:\s+as\s+([\w$]+))?\s*,?/g, (item, name, alias) => {
      const local = (alias ?? name).replace(/\$/g, '\\$');
      return new RegExp(`(?<![\\w$])${local}(?![\\w$])`).test(body) ? item : blank(item);
    });
    return whole.replace(names, () => kept);
  });
}

/** Test files written for CommonJS expect these to exist. */
function commonJsNames(code, url) {
  const missing = (name) => new RegExp(`(?<![\\w$.])${name}(?![\\w$])`).test(code) && !new RegExp(`(?:const|let|var|function)\\s+${name}\\b`).test(code);
  const path = JSON.stringify(fileURLToPath(url));
  let prefix = '';
  if (missing('__filename')) prefix += `const __filename = ${path};`;
  if (missing('__dirname')) prefix += `const __dirname = ${JSON.stringify(dirname(fileURLToPath(url)))};`;
  if (missing('require')) prefix += `const require = process.getBuiltinModule('node:module').createRequire(${path});`;
  return prefix;
}

function load(url, context, next) {
  if (!url.startsWith('file:') || url.includes('/node_modules/')) return next(url, context);
  const path = fileURLToPath(url);
  const source = readFileSync(path, 'utf8');
  loaded.set(path, source);
  if (TYPESCRIPT.test(path)) {
    const code = dropTypeImports(compile(source));
    if (path.endsWith('.cts') || !/^\s*(?:import|export)\b/m.test(code)) return { format: 'commonjs', source: code, shortCircuit: true };
    return { format: 'module', source: commonJsNames(code, url) + code, shortCircuit: true };
  }
  if (path.endsWith('.json') && context.conditions?.includes('import')) {
    return { format: 'module', source: `export default ${source};`, shortCircuit: true };
  }
  return next(url, context);
}

registerHooks({ resolve, load });
