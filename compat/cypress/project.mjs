// The project's settings: `cypress.config`, `cypress.env.json`, `CYPRESS_*` and what the project's own code makes of them.
import { existsSync, readFileSync } from 'node:fs';
import { createRequire, registerHooks } from 'node:module';
import { arch, platform } from 'node:os';
import { basename, dirname, isAbsolute, join, relative, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { reporterOf } from './reporter.mjs';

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
const COMPONENT = {
  indexHtmlFile: 'cypress/support/component-index.html', specPattern: '**/*.cy.{js,jsx,ts,tsx}', supportFile: 'cypress/support/component.{js,jsx,ts,tsx}', viewportHeight: 500, viewportWidth: 500,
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

/** The versions whose behaviour was looked at, each in Cypress itself. */
const KNOWN_VERSIONS = [13, 16];

/** The project's own version: what is installed counts, then what its package.json asks for. */
const versionIn = (root) => {
  const from = createRequire(join(root, 'package.json'));
  let version;
  try {
    version = JSON.parse(readFileSync(from.resolve('cypress/package.json'), 'utf8')).version;
  } catch {
    const path = join(root, 'package.json');
    const { dependencies, devDependencies } = existsSync(path) ? JSON.parse(readFileSync(path, 'utf8')) : {};
    version = /\d+(\.\d+){0,2}/.exec(devDependencies?.cypress ?? dependencies?.cypress ?? '')?.[0];
  }
  const [first, last] = KNOWN_VERSIONS;
  if (!version) throw new Error(`EveryTest does not know which version of Cypress ${root} is written for: it is not installed, and package.json does not name it. Tests mean different things in different versions, so add "cypress" to devDependencies, for example "^${last}.0.0".`);
  const major = Number.parseInt(version, 10);
  if (major < first || major > last) throw new Error(`EveryTest runs tests for Cypress ${first} to ${last}, and this project has Cypress ${version}. Tests may mean something else there, so nothing was run.`);
  return version;
};

const supportIn = (root, wanted) => {
  if (wanted === false) return null;
  const { extensions } = /\{(?<extensions>[^}]+)\}$/.exec(wanted)?.groups ?? {};
  const all = extensions ? extensions.split(',').map((one) => wanted.replace(/\{[^}]+\}$/, one)) : [wanted];
  const found = all.map((one) => resolve(root, one)).find((path) => existsSync(path));
  if (!found) throw new Error(`Your project does not contain a default supportFile. We expect a file matching the filepath \`${wanted}\` to exist.\n\nIf a support file is not necessary for your project, set \`supportFile\` to \`false\`.`);
  return found;
};

/** `a=1,b=x` or JSON, as the options `--config`, `--env` and `--expose` have it. A comma belongs to the value unless a name follows. */
const listed = (text) => {
  if (!text) return {};
  if (text.startsWith('{')) return JSON.parse(text);
  return Object.fromEntries(text.split(/,(?=[^,=[\]{}]+=)/).map((one) => [one.slice(0, one.indexOf('=')), read(one.slice(one.indexOf('=') + 1))]));
};

/** `said` is what the options of `cypress run` say. */
export const loadProject = async (given, directory, overrides = {}, said = {}) => {
  const path = given ? resolve(directory, given) : CONFIGS.map((name) => join(directory, name)).find((one) => existsSync(one));
  if (!path) throw new Error(`there is no cypress.config in ${directory}`);
  const root = dirname(path);
  const module = await import(pathToFileURL(path).href);
  const written = module.default?.default ?? module.default ?? module;
  const { e2e, component, ...common } = written;
  const testingType = said.component ? 'component' : 'e2e';
  if (!written[testingType]) throw new Error(`${path} says nothing about \`${testingType}\`, so nothing was run${testingType === 'e2e' && component ? '. Its component tests run with --component' : ''}`);
  const { setupNodeEvents, ...own } = written[testingType];
  const version = versionIn(root);
  const major = Number.parseInt(version, 10);

  const config = { ...DEFAULTS, ...(said.component && COMPONENT), ...(major < 16 && { keystrokeDelay: 10, execTimeout: 60000 }), ...common, ...own };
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
  const { env, expose, e2e: _, component: __, ...asked } = listed(said.config);
  Object.assign(config, asked, listed(said.config)[testingType], overrides);
  Object.assign(config.env, env, listed(said.env));
  if (expose || said.expose) config.expose = { ...config.expose, ...expose, ...listed(said.expose) };
  if (said.reporter) config.reporter = said.reporter;
  if (said.reporterOptions) config.reporterOptions = listed(said.reporterOptions);
  if (config.testIsolation === 'on') config.testIsolation = true;
  for (const name of FOLDERS) if (config[name] !== false) config[name] = isAbsolute(config[name]) ? config[name] : join(root, config[name]);
  Object.assign(config, { projectRoot: root, projectName: basename(root), configFile: given ? relative(directory, path) : path, version, isTextTerminal: true, isInteractive: false, testingType, platform: platform(), arch: arch(), browsers: [], cypressBinaryRoot: root });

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
  // What is for the other kind of test is none of this one.
  const others = said.component && e2e ? [e2e.specPattern ?? DEFAULTS.specPattern].flat() : [];
  return { root, others, specs: said.spec, path, config, major, version, handlers, tasks, support: supportIn(root, config.supportFile), Reporter: reporterOf({ root, config }) };
};
const KNOWN = ['after:browser:launch', 'after:run', 'after:screenshot', 'after:spec', 'before:browser:launch', 'before:run', 'before:spec', 'dev-server:start', 'file:preprocessor'];
