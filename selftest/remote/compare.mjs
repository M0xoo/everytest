// Runs suites here and on another machine, and prints every test that ends differently, says something else or leaves
// other files.
// usage: node compare.mjs <everytest binary> <machine> <folder with a config>…   (folders are named from the repository)
import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';

const [everytest, machine, ...folders] = process.argv.slice(2);
const repository = resolve(import.meta.dirname, '../..');
const plain = (text, project) => (text ?? '').replaceAll(project, '.').replace(/\d+(\.\d+)?\s?m?s\b/g, 'TIME').replaceAll('127.0.0.1', 'localhost').replace(/localhost:\d+/g, 'localhost');

async function run(command, args, cwd, env = {}) {
  const child = spawn(command, args, { cwd, env: { ...process.env, NO_COLOR: '1', ...env } });
  let said = '';
  for (const stream of [child.stdout, child.stderr]) stream.on('data', text => (said += text));
  const code = await new Promise(done => child.on('close', done));
  return { said, code };
}

/** What there is to compare of every run of every test, by its name. */
function outcomes(report, project) {
  const found = new Map();
  const visit = (suite, titles) => {
    for (const inner of suite.suites ?? []) visit(inner, [...titles, inner.title]);
    for (const spec of suite.specs ?? []) {
      for (const { projectName, results } of spec.tests) {
        for (const { retry, status, attachments, errors, stdout, stderr } of results) {
          const name = [projectName, ...titles, spec.title, `run ${retry + 1}`].filter(Boolean).join(' › ');
          const files = attachments.map(({ name, contentType, path }) => {
            const isHere = !path || (path.startsWith(project) && existsSync(path));
            return `${name} ${contentType} ${path ? basename(path) : ''}${isHere ? '' : ' (not here)'}`;
          });
          found.set(name, {
            status,
            errors: errors.map(error => plain(error.message, project)),
            files: files.sort(),
            stdout: plain(stdout.map(({ text }) => text).join(''), project),
            stderr: plain(stderr.map(({ text }) => text).join(''), project),
          });
        }
      }
    }
  };
  visit(report, []);
  return found;
}

let differences = 0;
for (const folder of folders) {
  const all = realpathSync(mkdtempSync('/tmp/et-compare-'));
  const sides = [];
  for (const [side, on] of [['here', ['--no-session']], ['there', ['--on', machine]]]) {
    const project = join(all, side, basename(folder));
    mkdirSync(dirname(project));
    cpSync(join(repository, folder), project, { recursive: true, filter: path => basename(path) !== 'node_modules' });
    await run('git', ['init', '-q'], project);
    const began = performance.now();
    const { said, code } = await run(everytest, ['check', ...on, '--reporter=json'], project, { PLAYWRIGHT_JSON_OUTPUT_NAME: 'report.json' });
    const seconds = ((performance.now() - began) / 1000).toFixed(1);
    const report = join(project, 'report.json');
    if (!existsSync(report)) console.log(`${folder} ${side}: no report\n${said}`);
    sides.push({ code, seconds, breaks: said.split('is lost').length - 1, found: existsSync(report) ? outcomes(JSON.parse(readFileSync(report, 'utf8')), project) : new Map() });
  }
  const [here, there] = sides;
  const names = new Set([...here.found.keys(), ...there.found.keys()]);
  let different = here.code !== there.code || !names.size ? 1 : 0;
  for (const name of names) {
    const [one, other] = [here.found.get(name), there.found.get(name)];
    if (JSON.stringify(one) === JSON.stringify(other)) continue;
    different++;
    console.log(`${name}`);
    for (const key of ['status', 'errors', 'files', 'stdout', 'stderr']) {
      const [a, b] = [one, other].map(result => JSON.stringify(result?.[key]));
      if (a !== b) console.log(`    ${key} here:  ${a}\n    ${key} there: ${b}`);
    }
  }
  const passed = [...here.found.values()].filter(({ status }) => status === 'passed').length;
  console.log(`${folder}: ${names.size} runs, ${passed} passed here, ${different} differences, exit codes ${here.code} and ${there.code}, ${here.seconds} s and ${there.seconds} s, connection lost ${there.breaks} times`);
  differences += different;
  rmSync(all, { recursive: true });
}
process.exitCode = differences ? 1 : 0;
