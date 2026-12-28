// Reads a Playwright config and settles what each project runs with.
import { existsSync } from 'node:fs';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const NAMES = ['everytest.config.ts', 'everytest.config.js', 'everytest.config.mjs', 'playwright.config.ts', 'playwright.config.mts', 'playwright.config.js', 'playwright.config.mjs', 'playwright.config.cjs', 'playwright.config.cts'];

export async function loadConfig(path, directory) {
  const file = path ? resolve(directory, path) : NAMES.map((name) => join(directory, name)).find(existsSync);
  if (path && !existsSync(file)) throw new Error(`${file} does not exist`);
  let config = file ? (await import(pathToFileURL(file).href)).default : {};
  while (config?.default) config = config.default;
  return Object.assign(settle(config, file ? dirname(file) : directory), { source: config });
}

function settle(config, root) {
  const absolute = (path) => (isAbsolute(path) ? path : resolve(root, path));
  const testDir = absolute(config.testDir ?? '.');
  const projects = (config.projects?.length ? config.projects : [{ name: '' }]).map((project) => ({
    name: project.name ?? '',
    testDir: project.testDir ? absolute(project.testDir) : testDir,
    testMatch: [project.testMatch ?? config.testMatch ?? /.*\.(spec|test)\.[cm]?[jt]sx?$/].flat(),
    testIgnore: [project.testIgnore ?? config.testIgnore ?? []].flat(),
    grep: [project.grep ?? config.grep ?? []].flat(),
    grepInvert: [project.grepInvert ?? config.grepInvert ?? []].flat(),
    dependencies: project.dependencies ?? [],
    retries: project.retries ?? config.retries ?? 0,
    timeout: project.timeout ?? config.timeout ?? 30_000,
    fullyParallel: project.fullyParallel ?? config.fullyParallel ?? false,
    expect: { ...config.expect, ...project.expect },
    metadata: project.metadata ?? config.metadata ?? {},
    outputDir: absolute(project.outputDir ?? config.outputDir ?? 'test-results'),
    use: { ...config.use, ...project.use },
  }));
  return {
    root, projects,
    workers: config.workers,
    forbidOnly: config.forbidOnly ?? false,
    maxFailures: config.maxFailures ?? 0,
    globalSetup: [config.globalSetup ?? []].flat().map(absolute),
    globalTeardown: [config.globalTeardown ?? []].flat().map(absolute),
    webServers: [config.webServer ?? []].flat().map((server) => ({
      command: server.command,
      cwd: server.cwd ? absolute(server.cwd) : root,
      url: server.url ?? (server.port ? `http://localhost:${server.port}` : null),
      reuse: server.reuseExistingServer ?? false,
      timeout: server.timeout ?? 60_000,
      env: server.env ?? {},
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
