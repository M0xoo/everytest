// Runs one spec per feature with Playwright and with the Rust engine, and prints every test that ends differently
// or leaves other files or answers behind.
// usage: node features.mjs <everytest binary>   (with @playwright/test installed here)
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';

const PLAYWRIGHT = [process.execPath, resolve(import.meta.dirname, 'node_modules/@playwright/test/cli.js'), 'test'];
const EVERYTEST = [resolve(process.argv[2]), 'check', '--no-session'];

/** How every run of every test ended, by its name. */
async function outcomes(folder, [command, ...given], runtime = 'native') {
  const output = mkdtempSync(join(tmpdir(), 'features-'));
  const report = join(output, 'report.json');
  const env = { ...process.env, PLAYWRIGHT_JSON_OUTPUT_NAME: report, EVERYTEST_RUNTIME: runtime, NO_COLOR: '1' };
  delete env.FORCE_COLOR;
  const args = [...given, '--reporter=json', `--output=${join(output, 'results')}`];
  let said = '';
  const child = spawn(command, args, { cwd: join(import.meta.dirname, folder), env });
  for (const stream of [child.stdout, child.stderr]) stream.on('data', (text) => (said += text));
  await new Promise((done) => child.on('close', done));
  const found = new Map();
  const visit = (suite, titles) => {
    for (const inner of suite.suites ?? []) visit(inner, [...titles, inner.title]);
    for (const spec of suite.specs ?? []) {
      for (const { projectName, results } of spec.tests) {
        for (const { retry, status, attachments, annotations = [], errors } of results) {
          const files = attachments.filter(({ name }) => name !== 'error-context');
          const left = files.map(
            ({ name, contentType, path }) => `${name} ${contentType} ${path ? basename(path) : ''}`,
          );
          const answers = annotations.filter(({ type }) => type.startsWith('answers ')).map(({ type, description }) => `${type}: ${description}`);
          const name = [projectName, ...titles, spec.title, `run ${retry + 1}`].filter(Boolean).join(' › ');
          found.set(name, { ending: [status, ...left.sort(), ...answers].join(', '), error: errors[0]?.message ?? '' });
        }
      }
    }
  };
  try {
    visit(JSON.parse(readFileSync(report, 'utf8')), []);
  } catch {
    console.log(said);
  }
  rmSync(output, { recursive: true });
  return found;
}

let differences = 0;
let count = 0;
function compare(title, folder, theirs, mine) {
  for (const name of new Set([...theirs.keys(), ...mine.keys()])) {
    count++;
    const [expected, found] = [theirs.get(name), mine.get(name)];
    const isFine = expected?.ending === found?.ending && (folder === 'artifacts' || found.ending.startsWith('passed'));
    if (isFine) continue;
    differences++;
    console.log(
      `${title} › ${name}\n    playwright: ${expected?.ending} ${expected?.error}\n    everytest: ${found?.ending} ${found?.error}`,
    );
  }
}
for (const folder of ['features', 'artifacts']) compare(folder, folder, await outcomes(folder, PLAYWRIGHT), await outcomes(folder, EVERYTEST));
// The matchers of the Node runtime are not those of the engine.
const matchers = await outcomes('features', [...PLAYWRIGHT, 'matchers-']);
compare('features in Node', 'features', matchers, await outcomes('features', [...EVERYTEST, 'matchers-'], 'node'));
console.log(`${count} runs, ${differences} ended differently`);
process.exitCode = differences || !count ? 1 : 0;
