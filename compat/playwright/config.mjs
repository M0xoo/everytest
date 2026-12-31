// Reads a Playwright config and settles what each project runs with.
import { existsSync } from 'node:fs';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { useTsconfig } from './loader.mjs';

const NAMES = ['everytest.config.ts', 'everytest.config.js', 'everytest.config.mjs', 'playwright.config.ts', 'playwright.config.mts', 'playwright.config.js', 'playwright.config.mjs', 'playwright.config.cjs', 'playwright.config.cts'];

export async function loadConfig(path, directory, overrides) {
  const file = path ? resolve(directory, path) : NAMES.map((name) => join(directory, name)).find(existsSync);
  if (path && !existsSync(file)) throw new Error(`${file} does not exist`);
  if (overrides.tsconfig) useTsconfig(resolve(directory, overrides.tsconfig));
  let config = file ? (await import(pathToFileURL(file).href)).default : {};
  while (config?.default) config = config.default;
  if (overrides.projects && config.projects) throw new Error('Cannot use --browser option when configuration file defines projects. Specify browserName in the projects instead.');
  const root = file ? dirname(file) : directory;
  if (config?.tsconfig !== undefined) {
    if (typeof config.tsconfig !== 'string') throw new Error('config.tsconfig must be a string');
    const tsconfig = resolve(root, config.tsconfig);
    if (!existsSync(tsconfig)) throw new Error('config.tsconfig does not exist');
    if (!overrides.tsconfig) useTsconfig(tsconfig);
  }
  config = replaced(config, overrides);
  return Object.assign(settle(config, root), { source: config });
}

/** The config with what the command line replaces in it, for every project. */
function replaced(config, overrides) {
  const replace = (below) => ({ ...below, ...overrides, use: { ...below.use, ...overrides.use } });
  return { ...replace(config), ...(config.projects && { projects: config.projects.map(replace) }) };
}

/** Variables as a process takes them, without those of the worker. */
function texts({ TEST_WORKER_INDEX, TEST_PARALLEL_INDEX, ...variables }) {
  return Object.fromEntries(Object.entries(variables).filter(([, value]) => value !== undefined).map(([name, value]) => [name, String(value)]));
}

const pattern = (value) => (value ? { source: value.source, flags: value.flags } : null);

function settle(config, root) {
  const absolute = (path) => (isAbsolute(path) ? path : resolve(root, path));
  const testDir = absolute(config.testDir ?? '.');
  // the address of the one server that is known by its port; the server and the tests are told, too
  const port = config.webServer?.port;
  if (port) process.env.PLAYWRIGHT_TEST_BASE_URL = `http://localhost:${port}`;
  const baseURL = process.env.PLAYWRIGHT_TEST_BASE_URL;
  const shared = { ...(baseURL && { baseURL }), ...config.use };
  const projects = (config.projects?.length ? config.projects : [{ name: '' }]).map((project) => ({
    name: project.name ?? '',
    testDir: project.testDir ? absolute(project.testDir) : testDir,
    respectGitIgnore: project.respectGitIgnore ?? config.respectGitIgnore ?? !(project.testDir || config.testDir),
    testMatch: [project.testMatch ?? config.testMatch ?? /.*\.(spec|test)\.[cm]?[jt]sx?$/].flat(),
    testIgnore: [project.testIgnore ?? config.testIgnore ?? []].flat(),
    grep: [project.grep ?? config.grep ?? []].flat(),
    grepInvert: [project.grepInvert ?? config.grepInvert ?? []].flat(),
    dependencies: project.dependencies ?? [],
    teardown: project.teardown ?? null,
    workers: project.workers,
    retries: project.retries ?? config.retries ?? 0,
    repeatEach: project.repeatEach ?? config.repeatEach ?? 1,
    timeout: project.timeout ?? config.timeout ?? 30_000,
    fullyParallel: project.fullyParallel ?? config.fullyParallel ?? false,
    expect: { ...config.expect, ...project.expect },
    metadata: project.metadata ?? config.metadata ?? {},
    outputDir: absolute(project.outputDir ?? config.outputDir ?? 'test-results'),
    use: { ...shared, ...project.use },
  }));
  return {
    root, projects, testDir,
    reporter: config.reporter ?? null,
    workers: config.workers,
    forbidOnly: config.forbidOnly ?? false,
    maxFailures: config.maxFailures ?? 0,
    shard: config.shard ?? null,
    globalTimeout: config.globalTimeout ?? 0,
    failOnFlakyTests: config.failOnFlakyTests ?? false,
    quiet: config.quiet ?? false,
    globalSetup: [config.globalSetup ?? []].flat().map(absolute),
    globalTeardown: [config.globalTeardown ?? []].flat().map(absolute),
    webServers: [config.webServer ?? []].flat().map((server) => ({
      command: server.command,
      cwd: server.cwd ? absolute(server.cwd) : root,
      url: server.url ?? (server.port ? `http://localhost:${server.port}` : null),
      by_port: server.port !== undefined,
      ignore_https_errors: server.ignoreHTTPSErrors ?? false,
      reuse: server.reuseExistingServer ?? false,
      timeout: server.timeout || 60_000,
      env: texts({ BROWSER: 'none', ...(!process.env.NO_COLOR && { FORCE_COLOR: '1', DEBUG_COLORS: '1' }), ...process.env, ...server.env }),
      name: server.name ?? null,
      prints_out: server.stdout === 'pipe',
      prints_err: (server.stderr ?? 'pipe') === 'pipe',
      out_when_ready: pattern(server.wait?.stdout),
      err_when_ready: pattern(server.wait?.stderr),
      shutdown: server.gracefulShutdown ? { timeout: 0, ...server.gracefulShutdown } : null,
    })),
  };
}

/** Whether a path or title matches any of the patterns; strings are globs. */
export function matchesAny(patterns, text) {
  return patterns.some((pattern) => (pattern instanceof RegExp ? new RegExp(pattern.source, pattern.flags.replace(/[gy]/g, '')).test(text) : globRegex(pattern).test(text)));
}

function globRegex(glob) {
  const source = glob.replace(/\*\*\/|\*\*|\*|\?|\{([^}]*)\}|[@+](?:\()([^)]*)\)|[.+^$()|[\]\\]/g, (token, braces, choices) => {
    if (token === '**/') return '(?:.*/)?';
    if (token === '**') return '.*';
    if (token === '*') return '[^/]*';
    if (token === '?') return '[^/]';
    if (braces !== undefined) return `(?:${braces.split(',').join('|')})`;
    if (choices !== undefined) return `(?:${choices})`;
    return `\\${token}`;
  });
  return new RegExp(`(?:^|/)${source}$`);
}
