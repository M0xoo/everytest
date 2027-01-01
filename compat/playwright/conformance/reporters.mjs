// Compares the reports that Playwright's own code writes, about its run and that of EveryTest.
// What EveryTest writes by itself is in selftest/core/reporters.spec.ts, with the same tests.
// usage: node reporters.mjs <everytest binary>   (with @playwright/test installed here)
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

// Next to node_modules, where the tests find Playwright.
const directory = mkdtempSync(join(import.meta.dirname, 'reports-'));
cpSync(join(import.meta.dirname, '../../../selftest/core/suites/reports'), directory, { recursive: true });
cpSync(join(import.meta.dirname, 'told.ts'), join(directory, 'told.ts'));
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

function json(text) {
  const { suites, stats, errors, config } = JSON.parse(text);
  const { rootDir, forbidOnly, fullyParallel, globalTimeout, maxFailures, projects } = config;
  const known = projects.map(({ name, id, retries, repeatEach, timeout, testDir }) => ({ name, id, retries, repeatEach, timeout, testDir }));
  return essence({ suites, stats, errors, config: { rootDir, forbidOnly, fullyParallel, globalTimeout, maxFailures, projects: known } });
}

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
for (const [reporter, read, make = (command) => run(command, reporter)] of [
  ['./told.ts', told],
  ['blob', (text) => json(text).suites, merged],
  ['html', JSON.parse, page],
]) {
  const [theirs, ours] = [PLAYWRIGHT, EVERYTEST].map((command) => JSON.stringify(read(make(command)), undefined, 1).split('\n'));
  let shown = 0;
  for (let at = 0; at < Math.max(theirs.length, ours.length) && shown < 12; at++) {
    if (theirs[at] === ours[at]) continue;
    shown++;
    console.log(`${reporter}:${at}\n    playwright: ${theirs[at]}\n    everytest:  ${ours[at]}`);
  }
  differences += shown > 0;
  console.log(`${shown ? '✗' : '✓'} ${reporter}: ${theirs.length} lines`);
}
rmSync(directory, { recursive: true });
process.exitCode = differences ? 1 : 0;
