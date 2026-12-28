// Runs the tests of examples/electron, and some that must fail, with Playwright and with EveryTest, prints every test they judge
// differently, and then how long both take for those that pass.
// usage: node compare.mjs <everytest binary> [rounds]   (with @playwright/test and electron installed here)
import { spawnSync } from 'node:child_process';
import { cpSync, readFileSync, rmSync } from 'node:fs';
import { cpus, loadavg } from 'node:os';

const directory = import.meta.dirname;
const [everytest, rounds = '5'] = process.argv.slice(2);
const example = `${directory}/example`;
rmSync(example, { recursive: true, force: true });
for (const name of ['app', 'tasks.spec.ts']) cpSync(`${directory}/../../../examples/electron/${name}`, `${example}/${name}`, { recursive: true });

const run = (command, args) => {
  const began = performance.now();
  const { stdout, stderr } = spawnSync(command, args, { cwd: directory, encoding: 'utf8', maxBuffer: 1 << 28 });
  return { stdout, stderr, seconds: (performance.now() - began) / 1000 };
};
// What a tool would run, as `file:line › title`.
const lists = {
  playwright(files) {
    const { stdout, stderr } = run('node_modules/.bin/playwright', ['test', '--list', '--reporter=json', ...files]);
    if (!stdout.startsWith('{')) throw new Error(stdout + stderr);
    const specsIn = (suite) => [...(suite.specs ?? []), ...(suite.suites ?? []).flatMap(specsIn)];
    return JSON.parse(stdout).suites.flatMap(specsIn).map(({ file, line, title }) => `${file}:${line} › ${title}`).sort();
  },
  everytest(files) {
    const { stdout } = run(everytest, ['check', '--no-session', '--list', ...files]);
    return stdout.split('\n').map((line) => line.trim()).filter((line) => line.includes(' › ')).sort();
  },
};
for (const files of [[], ['tasks.spec.ts']]) {
  const [theirs, mine] = [lists.playwright(files), lists.everytest(files)];
  if (!theirs.length || theirs.join('\n') !== mine.join('\n')) {
    throw new Error(`the lists of tests differ, so nothing is compared\nplaywright:\n${theirs.join('\n')}\neverytest:\n${mine.join('\n')}`);
  }
  console.log(`both list the same ${theirs.length} tests for ${files.join(' ') || 'the whole folder'}`);
}

const tools = {
  playwright(files) {
    const { stdout, stderr, seconds } = run('node_modules/.bin/playwright', ['test', '--reporter=json', ...files]);
    const verdicts = new Map();
    const visit = (suite) => {
      for (const { title, ok } of suite.specs ?? []) verdicts.set(title, ok ? 'passed' : 'failed');
      suite.suites?.forEach(visit);
    };
    if (!stdout.startsWith('{')) throw new Error(stdout + stderr);
    JSON.parse(stdout).suites.forEach(visit);
    return { verdicts, seconds };
  },
  everytest(files) {
    const last = `${directory}/.everytest/last-run.json`;
    rmSync(last, { force: true });
    const { stdout, seconds } = run(everytest, ['check', '--no-session', ...files]);
    const { tests } = JSON.parse(readFileSync(last, 'utf8'));
    return { verdicts: new Map(tests.map(({ title, verdict }) => [title.split(' › ').at(-1), verdict])), seconds, stdout };
  },
};

const theirs = tools.playwright([]);
const mine = tools.everytest([]);
const names = new Set([...theirs.verdicts.keys(), ...mine.verdicts.keys()]);
const different = [...names].filter((name) => theirs.verdicts.get(name) !== mine.verdicts.get(name));
for (const name of names) console.log(`${name}: playwright ${theirs.verdicts.get(name)}, everytest ${mine.verdicts.get(name)}`);
console.log(`${names.size} tests, ${different.length} judged differently`);
if (different.length) console.log(mine.stdout);

const times = { playwright: [], everytest: [] };
let passed = !different.length;
for (let round = 0; round < Number(rounds); round++) {
  const order = round % 2 ? ['everytest', 'playwright'] : ['playwright', 'everytest'];
  for (const tool of order) {
    const { verdicts, seconds } = tools[tool](['tasks.spec.ts']);
    const failed = [...verdicts].filter(([, verdict]) => verdict !== 'passed').map(([name]) => name);
    if (failed.length || !verdicts.size) {
      passed = false;
      console.log(`round ${round + 1}, ${tool} failed: ${failed.join(', ') || 'it ran nothing'}`);
    }
    times[tool].push(seconds);
  }
}
console.log(`${cpus().length} processors, load ${loadavg()[0].toFixed(1)}, one worker, no session kept`);
for (const [tool, seconds] of Object.entries(times)) {
  const sorted = seconds.toSorted((a, b) => a - b);
  if (sorted.length) console.log(`${tool}: median ${sorted[sorted.length >> 1].toFixed(2)} s of ${seconds.map((s) => s.toFixed(2)).join(', ')}`);
}
process.exitCode = passed ? 0 : 1;
