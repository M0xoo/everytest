// The project's settings: `cypress.config`, `cypress.env.json`, `CYPRESS_*` and what the project's own code makes of them.
import { existsSync, readFileSync } from 'node:fs';
import { createRequire, registerHooks } from 'node:module';
import { arch, platform } from 'node:os';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const STAND_IN = new URL('./module.mjs', import.meta.url).href;
registerHooks({
  resolve: (specifier, context, next) => (specifier === 'cypress' ? { url: STAND_IN, format: 'module', shortCircuit: true } : next(specifier, context)),
});

export const CONFIGS = ['ts', 'js', 'mjs', 'cjs', 'mts', 'cts'].map((extension) => `cypress.config.${extension}`);

const DEFAULTS = {
  animationDistanceThreshold: 5, baseUrl: null, blockHosts: null, chromeWebSecurity: true, defaultCommandTimeout: 4000, downloadsFolder: 'cypress/downloads', env: {}, excludeSpecPattern: '*.hot-update.js', fileServerFolder: '', fixturesFolder: 'cypress/fixtures',
  includeShadowDom: false, keystrokeDelay: 0, modifyObstructiveCode: true, numTestsKeptInMemory: 0, pageLoadTimeout: 60000, port: null, projectId: null, redirectionLimit: 20, reporter: 'spec', reporterOptions: null, requestTimeout: 5000, responseTimeout: 30000,
  retries: { runMode: 0, openMode: 0 }, screenshotOnRunFailure: true, screenshotsFolder: 'cypress/screenshots', scrollBehavior: 'top', slowTestThreshold: 10000, specPattern: 'cypress/e2e/**/*.cy.{js,jsx,ts,tsx}', supportFile: 'cypress/support/e2e.{js,jsx,ts,tsx}',
  taskTimeout: 60000, testIsolation: true, trashAssetsBeforeRuns: true, userAgent: null, video: false, videosFolder: 'cypress/videos', viewportHeight: 660, viewportWidth: 1000, waitForAnimations: true, watchForFileChanges: false,
};
const FOLDERS = ['downloadsFolder', 'fileServerFolder', 'fixturesFolder', 'screenshotsFolder', 'videosFolder'];

/** A value from the environment or the command line. */
const read = (text) => {
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
};

const versionIn = (root) => {
  try {
    return JSON.parse(readFileSync(createRequire(join(root, 'package.json')).resolve('cypress/package.json'), 'utf8')).version;
  } catch {
    return '16.0.0';
  }
};

const supportIn = (root, wanted) => {
  if (wanted === false) return null;
  const { extensions } = /\{(?<extensions>[^}]+)\}$/.exec(wanted)?.groups ?? {};
  const all = extensions ? extensions.split(',').map((one) => wanted.replace(/\{[^}]+\}$/, one)) : [wanted];
  const found = all.map((one) => resolve(root, one)).find((path) => existsSync(path));
  if (!found) throw new Error(`Your project does not contain a default supportFile. We expect a file matching the filepath \`${wanted}\` to exist.\n\nIf a support file is not necessary for your project, set \`supportFile\` to \`false\`.`);
  return found;
};

export const loadProject = async (given, directory, overrides = {}) => {
  const path = given ? resolve(directory, given) : CONFIGS.map((name) => join(directory, name)).find((one) => existsSync(one));
  if (!path) throw new Error(`there is no cypress.config in ${directory}`);
  const root = dirname(path);
  const module = await import(pathToFileURL(path).href);
  const written = module.default?.default ?? module.default ?? module;
  const { e2e, component: _, ...common } = written;
  if (!e2e) throw new Error(`${path} says nothing about \`e2e\`, and EveryTest cannot run tests of components yet`);
  const { setupNodeEvents, ...own } = e2e;
  const version = versionIn(root);
  const major = Number.parseInt(version, 10);

  const config = { ...DEFAULTS, ...(major < 16 && { keystrokeDelay: 10, execTimeout: 60000 }), ...common, ...own };
  const envFile = join(root, 'cypress.env.json');
  config.env = { ...common.env, ...own.env, ...(existsSync(envFile) && JSON.parse(readFileSync(envFile, 'utf8'))) };
  if (common.expose || own.expose) config.expose = { ...common.expose, ...own.expose };
  for (const [name, value] of Object.entries(process.env)) {
    const [, key] = /^cypress_(.+)$/i.exec(name) ?? [];
    if (!key || ['RUN_BINARY', 'INSTALL_BINARY', 'CACHE_FOLDER', 'RECORD_KEY', 'INTERNAL_ENV', 'VERIFY_TIMEOUT', 'CRASH_REPORTS'].includes(key)) continue;
    const setting = key.includes('_') || key === key.toUpperCase() ? key.toLowerCase().replace(/_(.)/g, (_all, letter) => letter.toUpperCase()) : key;
    if (setting in config && setting !== 'env') config[setting] = read(value);
    else config.env[key] = read(value);
  }
  Object.assign(config, overrides);
  if (config.testIsolation === 'on') config.testIsolation = true;
  for (const name of FOLDERS) if (config[name] !== false) config[name] = isAbsolute(config[name]) ? config[name] : join(root, config[name]);
  Object.assign(config, { projectRoot: root, projectName: root.split('/').at(-1), configFile: path, version, isTextTerminal: true, isInteractive: false, testingType: 'e2e', platform: platform(), arch: arch(), browsers: [], cypressBinaryRoot: root });

  const handlers = new Map();
  const tasks = {};
  const on = (event, handler) => {
    if (event === 'task') Object.assign(tasks, handler);
    else if (KNOWN.includes(event)) handlers.set(event, handler);
    else throw new Error(`Your configFile threw an error: \`on('${event}')\` is no event that Cypress has.\n\nThe following are valid events:\n- ${KNOWN.concat('task').join('\n- ')}`);
  };
  const changed = await setupNodeEvents?.(on, config);
  if (changed && typeof changed === 'object') Object.assign(config, changed);
  if (typeof config.retries === 'number') config.retries = { runMode: config.retries, openMode: config.retries };
  return { root, path, config, major, version, handlers, tasks, support: supportIn(root, config.supportFile) };
};
const KNOWN = ['after:browser:launch', 'after:run', 'after:screenshot', 'after:spec', 'before:browser:launch', 'before:run', 'before:spec', 'dev-server:start', 'file:preprocessor'];
