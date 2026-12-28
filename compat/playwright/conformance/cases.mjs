// Runs small projects that show what suites of real projects need, with Playwright and with EveryTest, and prints every
// test they judge differently. usage: node cases.mjs <everytest binary> [case...]   (with @playwright/test installed here)
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { read } from '../../real/judge.mjs';

const [everytest, ...asked] = process.argv.slice(2);
const playwright = resolve(import.meta.dirname, 'node_modules/.bin/playwright');
const cases = asked.length ? asked : readdirSync(join(import.meta.dirname, 'cases')).sort();
const folder = mkdtempSync(join(tmpdir(), 'cases-'));

function run(name, command) {
  const report = join(folder, 'report.json');
  rmSync(report, { force: true });
  const env = { ...process.env, CI: '1', NO_COLOR: '1', PLAYWRIGHT_JSON_OUTPUT_FILE: report, PLAYWRIGHT_JSON_OUTPUT_NAME: report };
  const options = { cwd: join(import.meta.dirname, 'cases', name), env, encoding: 'utf8', timeout: 60_000 };
  const { stdout, stderr, status } = spawnSync(command[0], [...command.slice(1), '--reporter=json'], options);
  const tests = existsSync(report) ? read(JSON.parse(readFileSync(report, 'utf8'))) : new Map();
  return { status, tests, said: stdout + stderr };
}

let differences = 0;
let count = 0;
for (const name of cases) {
  const [theirs, mine] = [run(name, [playwright, 'test']), run(name, [resolve(everytest), 'check'])];
  const problems = [];
  if (!theirs.tests.size) problems.push(`Playwright ran nothing\n${theirs.said.slice(-1500)}`);
  if (theirs.status !== mine.status) problems.push(`exit code: playwright ${theirs.status}, everytest ${mine.status}`);
  for (const test of new Set([...theirs.tests.keys(), ...mine.tests.keys()])) {
    count++;
    const [expected, got] = [theirs.tests.get(test), mine.tests.get(test)];
    if (expected?.verdict !== got?.verdict) problems.push(`${test}: playwright ${expected?.verdict} ${expected?.error ?? ''}, everytest ${got?.verdict} ${got?.error ?? ''}`);
  }
  if (!problems.length) continue;
  differences++;
  console.log(`${name}\n    ${problems.join('\n    ')}${mine.tests.size ? '' : `\n${mine.said.slice(-1500)}`}`);
}
rmSync(folder, { recursive: true });
console.log(`${cases.length} cases with ${count} tests, ${differences} judged differently`);
process.exitCode = differences ? 1 : 0;
