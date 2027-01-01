// Lets Node run test files as they are: TypeScript, extensionless imports, path aliases, and
// `@playwright/test` answered by us.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, realpathSync, statSync } from 'node:fs';
import { createRequire, findPackageJSON, registerHooks, stripTypeScriptTypes } from 'node:module';
import { dirname, join, resolve as resolvePath, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const API = new URL('./index.mjs', import.meta.url).href;
const PROVIDED = new Set(['everytest', '@playwright/test', 'playwright/test', '@playwright/test/reporter']);
/** What our own compiler imports for elements. */
const ELEMENTS = 'everytest/jsx-runtime';
const DECORATORS = 'everytest/decorators';
const PLAIN_ELEMENTS = new URL('./jsx-runtime.mjs', import.meta.url);
const TYPESCRIPT = /\.[cm]?tsx?$/;
const WITH_ELEMENTS = /\.[jt]sx$/;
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

/** The file that a path in another package of the same repository means, as `require` would find it: a file before a folder. */
function findInPackage(specifier, directory) {
  const [, name, path] = /^((?:@[^/]+\/)?[^/]+)\/(.+)$/.exec(specifier) ?? [];
  if (!name) return null;
  const home = join(directory, 'node_modules', name);
  if (!existsSync(home)) return directory === dirname(directory) ? null : findInPackage(specifier, dirname(directory));
  const place = realpathSync(home);
  if (place.split(sep).includes('node_modules')) return null;
  const description = join(place, 'package.json');
  if (existsSync(description) && JSON.parse(readFileSync(description, 'utf8')).exports) return null;
  return findFile(join(place, path));
}

/** The files of the project that are in use, as they were when they were loaded. */
export const loaded = new Map();

const aliasCache = new Map();

/** The tsconfig for all files, where they do not have the nearest one. */
let only;

/** Takes names from this tsconfig, in all files that are read from now on. */
export function useTsconfig(file) {
  only = file;
  aliasCache.clear();
  runtimes.clear();
}

/** `compilerOptions.paths` of the nearest tsconfig. */
function aliasesFor(directory) {
  if (aliasCache.has(directory)) return aliasCache.get(directory);
  const file = only ?? ['tsconfig.json', 'jsconfig.json'].map((name) => join(directory, name)).find(existsSync);
  const parent = dirname(directory);
  const aliases = file ? readAliases(file) : parent === directory ? [] : aliasesFor(parent);
  aliasCache.set(directory, aliases);
  return aliases;
}

/** A tsconfig, which may have comments. */
function readConfig(file) {
  const text = readFileSync(file, 'utf8').replace(/("(?:[^"\\]|\\.)*")|\/\/[^\n]*|\/\*[\s\S]*?\*\//g, '$1').replace(/,(\s*[}\]])/g, '$1');
  try {
    return JSON.parse(text);
  } catch {
    return {};
  }
}

/** The file that a tsconfig builds on. */
const baseOf = (file, config) =>
  typeof config.extends === 'string' && config.extends.startsWith('.') ? findFile(resolvePath(dirname(file), config.extends)) : null;

/** What a tsconfig and those it builds on say about names. The configs it refers to are added to `references`. */
function readNames(file, references, depth) {
  // configs may lead in circles
  if (depth > 10) return {};
  const config = readConfig(file);
  const folder = dirname(file);
  let names = {};
  for (const name of [config.extends ?? []].flat()) {
    const base = extended(folder, name);
    if (base) names = { ...names, ...readNames(base, references, depth + 1) };
  }
  const { paths, baseUrl } = config.compilerOptions ?? {};
  if (baseUrl) names.base = resolvePath(folder, baseUrl);
  if (paths) Object.assign(names, { paths, from: folder });
  for (const { path } of config.references ?? []) {
    const reference = resolvePath(folder, path);
    references.push(...readAliases(isFile(reference) ? reference : join(reference, 'tsconfig.json'), depth + 1));
  }
  return names;
}

function extended(folder, name) {
  const existing = (path) => [path, `${path}.json`, join(path, 'tsconfig.json')].find(isFile);
  if (/^[./]/.test(name)) return existing(resolvePath(folder, name));
  for (let at = folder; ; at = dirname(at)) {
    const found = existing(join(at, 'node_modules', name));
    if (found || at === dirname(at)) return found;
  }
}

/** The aliases of a config, and then of each one it refers to; the most exact ones come first. */
function readAliases(file, depth = 0) {
  if (!isFile(file)) return [];
  const references = [];
  const { paths = {}, from, base } = readNames(file, references, depth);
  const aliases = Object.entries(paths).map(([alias, targets]) => {
    const [prefix, suffix] = alias.split('*');
    return { prefix, suffix, targets: targets.map((target) => resolvePath(base ?? from, target)) };
  });
  if (base) aliases.push({ prefix: '', suffix: '', targets: [join(base, '*')] });
  return [...aliases.sort((a, b) => b.prefix.length - a.prefix.length), ...references];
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

/** The package that makes elements for the files of a directory. */
function elementSource(directory) {
  let folder = directory;
  while (!existsSync(join(folder, 'tsconfig.json')) && folder !== dirname(folder)) folder = dirname(folder);
  for (let file = only ?? join(folder, 'tsconfig.json'); file && existsSync(file); ) {
    const config = readConfig(file);
    if (config.compilerOptions?.jsxImportSource) return config.compilerOptions.jsxImportSource;
    file = baseOf(file, config);
  }
  return 'react';
}

const runtimes = new Map();

/** The module that makes elements for the files of a directory: theirs, or ours if they have none. */
export function elementRuntime(directory) {
  if (!runtimes.has(directory)) runtimes.set(directory, findRuntime(directory));
  return runtimes.get(directory);
}

function findRuntime(directory) {
  try {
    return pathToFileURL(createRequire(join(directory, '_')).resolve(`${elementSource(directory)}/jsx-runtime`));
  } catch {
    return PLAIN_ELEMENTS;
  }
}

function resolve(specifier, context, next) {
  if (specifier === DECORATORS) return { url: new URL('./decorators.mjs', import.meta.url).href, format: 'module', shortCircuit: true };
  if (specifier === ELEMENTS) return next(elementRuntime(dirname(fileURLToPath(context.parentURL))).href, context);
  if (PROVIDED.has(specifier)) return { url: API, format: 'module', shortCircuit: true };
  const importer = context.parentURL?.startsWith('file:') ? fileURLToPath(context.parentURL) : null;
  if (importer && !importer.includes('/node_modules/') && !specifier.startsWith('node:')) {
    const directory = dirname(importer);
    const found = /^\.{0,2}\//.test(specifier) ? findFile(resolvePath(directory, specifier)) : resolveAlias(specifier, directory) ?? findInPackage(specifier, directory);
    // `require` knows files by their path, `import` by their address.
    const isRequired = context.conditions?.includes('require');
    if (found) return { ...next(isRequired ? found : pathToFileURL(found).href, context), shortCircuit: true };
  }
  return next(specifier, context);
}

/** Our own program. What a test does to its environment does not matter here. */
const EXECUTABLE = process.env.EVERYTEST_EXECUTABLE;
const writtenOut = join(import.meta.dirname, 'written-out');

/** Writes elements and decorators as calls, and drops imports of types. Our own program does so for all files that belong together at once. */
function writeOut(path, source) {
  const file = join(writtenOut, createHash('sha1').update(source).digest('hex'));
  if (!existsSync(file)) spawnSync(EXECUTABLE, ['for-node', path, writtenOut], { stdio: 'inherit' });
  if (!existsSync(file)) throw new SyntaxError(`cannot read ${path}`);
  return readFileSync(file, 'utf8');
}

/** Removes types, keeping every line and column where it was if there is nothing but types. Node 26 cannot do more than that. */
function compile(path, source) {
  try {
    return stripTypeScriptTypes(source);
  } catch (error) {
    if (error.code !== 'ERR_UNSUPPORTED_TYPESCRIPT_SYNTAX') throw error;
    const { stdout, stderr, status } = spawnSync(EXECUTABLE, ['untyped', path], { input: source, encoding: 'utf8', maxBuffer: 1 << 28 });
    if (status) throw new SyntaxError(stderr.trim());
    return stdout;
  }
}

/** The code of a file without its types, whether or not every import is used. */
export function toJavaScript(path, source) {
  if (TYPESCRIPT.test(path)) return compile(path, writeOut(path, source));
  return WITH_ELEMENTS.test(path) ? writeOut(path, source) : source;
}

const isCommonJs = (path) => path.endsWith('.cjs') || (path.endsWith('.js') && JSON.parse(readFileSync(findPackageJSON(pathToFileURL(path)), 'utf8')).type !== 'module');

/** Playwright compiles tests to CommonJS, where a name that a package does not have, or that only running it shows, is no error. */
function looseNames(code, path) {
  const { resolve: find } = createRequire(path);
  let count = 0;
  return code.replace(/\bimport\s+(?:([\w$]+)\s*,\s*)?\{([^;'"]*)\}\s*from\s*\/\*names\*\/((["'])([^"']+)\4)/g, (written, whole, names, source, _, specifier) => {
    try {
      const found = find(specifier);
      if (!found.includes(`${sep}node_modules${sep}`) || !isCommonJs(found)) return written;
    } catch {
      return written;
    }
    const all = `__names${count++}`;
    const variables = names.replace(/\/\*[\s\S]*?\*\/|\/\/.*/g, '').split(',').map((item) => item.trim()).filter(Boolean).map((item) => {
      const [name, local = name] = item.split(/\s+as\s+/);
      return `${local} = '${name}' in ${all} ? ${all}.${name} : (${all}['module.exports'] ?? ${all}.default)?.${name}`;
    });
    return `import ${whole ? `${whole}, ` : ''}* as ${all} from ${source}; var ${variables.join(', ')}${'\n'.repeat(written.split('\n').length - 1)}`;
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
  // styles are for the page, and nothing for the test
  if (/\.(?:css|less|scss)$/.test(url)) return { format: 'module', source: '', shortCircuit: true };
  if (!url.startsWith('file:') || url.includes('/node_modules/')) return next(url, context);
  const path = fileURLToPath(url);
  const source = readFileSync(path, 'utf8');
  loaded.set(path, source);
  if (TYPESCRIPT.test(path) || WITH_ELEMENTS.test(path)) {
    const code = looseNames(toJavaScript(path, source), path);
    if (path.endsWith('.cts') || !/^\s*(?:import|export)\b/m.test(source)) return { format: 'commonjs', source: code, shortCircuit: true };
    return { format: 'module', source: commonJsNames(code, url) + code, shortCircuit: true };
  }
  // Playwright compiles these to CommonJS, so that they can use its names next to `import`.
  if (path.endsWith('.js') && context.format !== 'module' && /^\s*(?:import|export)\b/m.test(source)) {
    return { format: 'module', source: commonJsNames(source, url) + source, shortCircuit: true };
  }
  if (path.endsWith('.json') && context.conditions?.includes('import')) {
    return { format: 'module', source: `export default ${source};`, shortCircuit: true };
  }
  return next(url, context);
}

registerHooks({ resolve, load });
