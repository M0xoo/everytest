// The webpack that Next.js brings, with the config that Next.js makes for the browser.
import { existsSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { majorOf } from './components.mjs';

/** They reload a page, write for the server, or look for the pages of an app. */
const NOT_OURS = ['BuildManifestPlugin', 'ClientReferenceManifestPlugin', 'CopyFilePlugin', 'EvalSourceMapDevToolPlugin', 'HotModuleReplacementPlugin', 'MemoryWithGcCachePlugin', 'NextFontManifestPlugin', 'NextJsRequireCacheHotReloader', 'ReactFreshWebpackPlugin', 'ReactLoadablePlugin'];

/** The rules without what refreshes a page, and with styles for the whole page wherever they are imported. */
const rulesOf = (rules) =>
  rules.map((rule) => {
    if (!rule || typeof rule !== 'object') return rule;
    const now = { ...rule };
    if (now.oneOf) now.oneOf = rulesOf(now.oneOf);
    if (now.options?.hasReactRefresh) now.options = { ...now.options, hasReactRefresh: false };
    if (Array.isArray(now.use)) now.use = rulesOf(now.use.filter((one) => !/react-refresh/.test(one?.loader ?? one)));
    else if (now.use && typeof now.use === 'object') [now.use] = rulesOf([now.use]);
    if (now.issuer?.and?.some((one) => one instanceof RegExp && /_app$/.test(one.source))) delete now.issuer;
    return now;
  });

const isPlain = (value) => value && Object.getPrototypeOf(value) === Object.prototype;
/** The config of Next.js with what the project gives Cypress next to it. */
const merged = (one, more) => {
  const now = { ...one };
  for (const [name, value] of Object.entries(more)) {
    if (Array.isArray(now[name]) && Array.isArray(value)) now[name] = [...now[name], ...value];
    else now[name] = isPlain(now[name]) && isPlain(value) ? merged(now[name], value) : value;
  }
  return now;
};

export const nextConfigOf = async (root, { webpackConfig }) => {
  const major = majorOf(root, 'next');
  if (!major) throw new Error(`the component tests of ${root} are of Next.js, and it is not installed there`);
  if (major < 14) throw new Error(`component tests with Next.js ${major} are not supported, only with 14 and newer`);
  process.env.NODE_ENV ??= 'development';
  const load = createRequire(join(root, 'package.json'));
  const { COMPILER_NAMES } = load('next/dist/shared/lib/constants');
  const { default: loadConfig } = load('next/dist/server/config');
  const { default: make, loadProjectInfo } = load('next/dist/build/webpack-config');
  const { findPagesDir } = load('next/dist/lib/find-pages-dir');
  // With Cypress it is no phase of Next.js, so `.env.development` is not read.
  const config = await loadConfig('development', root);
  await load('next/dist/build/swc').loadBindings();
  const given = typeof webpackConfig === 'function' ? await webpackConfig() : webpackConfig;
  const own = merged(await make(root, {
    ...(await loadProjectInfo({ dir: root, config, dev: true })),
    ...findPagesDir(root),
    buildId: 'development',
    compilerType: COMPILER_NAMES.client,
    config,
    dev: true,
    encryptionKey: '',
    entrypoints: {},
    originalRedirects: [],
    originalRewrites: undefined,
    rewrites: { beforeFiles: [], afterFiles: [], fallback: [] },
    runWebpackSpan: load('next/dist/trace').trace('everytest'),
  }), given ?? {});
  return {
    own: {
      ...own,
      // Its own is kept in the folder of the app's build.
      cache: { type: 'memory' },
      module: { ...own.module, rules: rulesOf(own.module.rules) },
      plugins: own.plugins.filter((plugin) => !NOT_OURS.includes(plugin?.constructor.name)),
    },
    path: ['js', 'mjs', 'ts', 'mts'].map((end) => join(root, `next.config.${end}`)).find(existsSync),
    webpack: load('next/dist/compiled/webpack/webpack').webpack,
  };
};
