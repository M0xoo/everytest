// Compares the reports for other programs that Playwright and EveryTest write about the same tests.
// usage: node reporters.mjs <everytest binary>   (with @playwright/test installed here)
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const directory = join(import.meta.dirname, 'reports');
const PLAYWRIGHT = [resolve(import.meta.dirname, 'node_modules/.bin/playwright'), 'test'];
const EVERYTEST = [resolve(process.argv[2]), 'check', '--no-session'];

function run([command, ...before], reporter, environment = {}) {
  const env = { ...process.env, NO_COLOR: '1', CI: '1', GITHUB_WORKSPACE: import.meta.dirname, ...environment };
  delete env.FORCE_COLOR;
  return spawnSync(command, [...before, `--reporter=${reporter}`], { cwd: directory, env, encoding: 'utf8' }).stdout;
}

/** What has to be the same: not how long it took, which worker did it, or how an error is worded. */
function essence(value, name) {
  if (Array.isArray(value)) {
    const items = value.filter((item) => item?.name !== 'error-context').map((item) => essence(item));
    if (name === 'suites') items.sort((a, b) => (a.title + a.line < b.title + b.line ? -1 : 1));
    return items;
  }
  if (value === null || typeof value !== 'object') return typeof value === 'string' ? value.replace(/^.*test-results/, '').replace(/\x1b\[\d+m/g, '') : value;
  const left = ['duration', 'startTime', 'workerIndex', 'parallelIndex', 'stack', 'snippet', 'actualWorkers'];
  const entries = Object.entries(value).filter(([key, inner]) => !left.includes(key) && inner !== undefined);
  return Object.fromEntries(entries.sort().map(([key, inner]) => [key, key === 'message' ? firstLine(inner) : essence(inner, key)]));
}

const firstLine = (text) => text.replace(/\x1b\[\d+m/g, '').replace(/^Error: /, '').replace(/ \/\/ .*$/m, '').split('\n')[0];

const FORMATS = {
  json(text) {
    const { suites, stats, errors, config } = JSON.parse(text);
    const { rootDir, forbidOnly, fullyParallel, globalTimeout, maxFailures, projects } = config;
    const known = projects.map(({ name, id, retries, repeatEach, timeout, testDir }) => ({ name, id, retries, repeatEach, timeout, testDir }));
    return essence({ suites, stats, errors, config: { rootDir, forbidOnly, fullyParallel, globalTimeout, maxFailures, projects: known } });
  },
  junit(text) {
    const plain = text
      .replace(/\x1b?\[\d+m/g, '')
      .replace(/(message="expect[^"]*?) \/\/ [^"]*"/g, '$1"')
      .replace(/(time|timestamp)="[^"]*"/g, '$1=""')
      .replace(/<(failure|error)([^>]*)>\n<!\[CDATA\[[^]*?\]\]>/g, '<$1$2>')
      .replace(/<stackTrace>[^]*?<\/stackTrace>/g, '')
      .replace(/\n\[\[ATTACHMENT\|[^\]]*error-context.md\]\]\n/g, '')
      .replace(/\n?Warning: attachment \S*error-context.md is missing/g, '')
      .replace(/<system-err>\s*<!\[CDATA\[\]\]>\s*<\/system-err>\n/g, '')
      .replace(/<system-out>\s*<!\[CDATA\[\]\]>\s*<\/system-out>\n/g, '');
    const [head, ...suites] = plain.split('<testsuite ');
    return [head, ...suites.map((suite) => suite.replace('\n</testsuites>', '').trim()).sort()].join('\n').split('\n');
  },
  github(text) {
    const lines = text.split('\n').filter((line) => line.startsWith('::error'));
    // Without a place in the code, Playwright says only the file, and EveryTest where the test is.
    return [...new Set(lines.map((line) => line.split('::')[1].replace(/(takes too long|should fail),line=.*/, '$1')))].sort();
  },
};

/** What `playwright merge-reports` makes of the blob reports of two halves of the tests. */
function merged(command) {
  const folder = mkdtempSync(join(tmpdir(), 'blobs-'));
  for (const shard of ['1/2', '2/2']) {
    run([...command, `--shard=${shard}`], 'blob', { PLAYWRIGHT_BLOB_OUTPUT_FILE: join(folder, `${shard[0]}.zip`) });
  }
  // Playwright may end before all of a long report is through a pipe.
  const report = join(folder, 'report.json');
  run([PLAYWRIGHT[0], 'merge-reports', folder], 'json', { PLAYWRIGHT_JSON_OUTPUT_NAME: report });
  const text = existsSync(report) ? readFileSync(report, 'utf8') : '{"config":{"projects":[]}}';
  rmSync(folder, { recursive: true });
  return text;
}

/** Whether there is a page to look at. */
function page(command) {
  const folder = mkdtempSync(join(tmpdir(), 'html-'));
  run(command, 'html', { PLAYWRIGHT_HTML_OUTPUT_DIR: folder, PLAYWRIGHT_HTML_OPEN: 'never' });
  const is_there = existsSync(join(folder, 'index.html'));
  rmSync(folder, { recursive: true });
  return JSON.stringify({ is_there });
}

const told = (text) => text.replace(/\x1b\[\d+m/g, '').split('\n').filter((line) => line.startsWith('told'));

let differences = 0;
for (const [reporter, read, environment, make = (command) => run(command, reporter, environment)] of [
  ['json', FORMATS.json],
  ['junit', FORMATS.junit],
  ['junit', FORMATS.junit, { PLAYWRIGHT_JUNIT_INCLUDE_RETRIES: '1', PLAYWRIGHT_JUNIT_INCLUDE_PROJECT_IN_TEST_NAME: '1', PLAYWRIGHT_JUNIT_ADD_FILE_ATTRIBUTE: '1', PLAYWRIGHT_JUNIT_SUITE_NAME: 'a & b' }],
  ['github', FORMATS.github],
  ['./told.ts', told],
  ['blob', (text) => FORMATS.json(text).suites, undefined, merged],
  ['html', JSON.parse, undefined, page],
]) {
  const [theirs, ours] = [PLAYWRIGHT, EVERYTEST].map((command) => JSON.stringify(read(make(command)), undefined, 1).split('\n'));
  let shown = 0;
  for (let at = 0; at < Math.max(theirs.length, ours.length) && shown < 12; at++) {
    if (theirs[at] === ours[at]) continue;
    shown++;
    console.log(`${reporter}:${at}\n    playwright: ${theirs[at]}\n    everytest:  ${ours[at]}`);
  }
  differences += shown > 0;
  console.log(`${shown ? '✗' : '✓'} ${reporter} ${JSON.stringify(environment ?? {})}: ${theirs.length} lines`);
}
process.exitCode = differences ? 1 : 0;
