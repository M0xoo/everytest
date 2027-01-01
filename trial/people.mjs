// usage: node people.mjs <recipe.json> <rounds> <everytest>: a project's own suite with Playwright and with EveryTest, in turns, compared test by test
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { cpus } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const [recipeFile, rounds, everytest] = process.argv.slice(2);
const recipe = JSON.parse(readFileSync(recipeFile, 'utf8'));
const checkout = resolve('project');
const folder = join(checkout, recipe.folder ?? '');
mkdirSync(checkout, { recursive: true });
const env = { ...process.env, CI: '1', NO_COLOR: '1', FORCE_COLOR: '0', ...recipe.env };
const testEnv = { ...env, ...recipe.testEnv };
const programs = [];
for (let at = folder; at.startsWith(checkout); at = dirname(at)) programs.push(join(at, 'node_modules/.bin'));
env.PATH = testEnv.PATH = [...programs, env.PATH].join(':');
const run = (command, cwd) => {
  if (spawnSync('bash', ['-ec', command], { cwd, env, stdio: ['ignore', 'inherit', 'inherit'] }).status) throw new Error(`${command} failed`);
};
run(`git init -q . && git fetch -q --depth=1 https://github.com/${recipe.repo} ${recipe.commit} && git checkout -q FETCH_HEAD`, checkout);
for (const command of recipe.install) run(command, folder);
run('playwright install --with-deps chromium', folder);
for (const { command, url } of recipe.start ?? []) {
  spawn('bash', ['-c', command], { cwd: folder, env: testEnv, stdio: 'ignore', detached: true }).unref();
  const end = Date.now() + 180_000;
  while (!(await fetch(url).then((answer) => answer.ok, () => false))) {
    if (Date.now() > end) throw new Error(`${command} does not answer at ${url}`);
    await sleep(500);
  }
}
const report = resolve('report.json');
const all = (suite, titles = []) => [
  ...(suite.specs ?? []).map((spec) => ({ spec, name: [...titles, spec.title].join(' > ') })),
  ...(suite.suites ?? []).flatMap((child) => all(child, [...titles, child.title])),
];
const middle = (list) => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)];
const tools = { playwright: ['playwright', 'test'], everytest: [resolve(everytest), 'check', '--no-session'] };
if (process.env.SHARED) tools['shared browser'] = [...tools.everytest, '--isolate', 'false'];
const names = Object.keys(tools);
const each = (make) => Object.fromEntries(names.map((name) => [name, make()]));
const [seconds, inside, durations] = [each(() => []), each(() => []), new Map()];
const verdicts = new Map();
let mine = [];
console.log(`MACHINE ${cpus().length} x ${cpus()[0].model}`);
for (const tool of names.slice(0, 2)) console.log(`VERSION ${spawnSync(tools[tool][0], ['--version'], { cwd: folder, env, encoding: 'utf8' }).stdout.trim()}`);
// The first round warms the project's own server and its caches, and does not count. Without it (COLD), EveryTest goes first.
for (let round = process.env.COLD ? 1 : 0; round <= Number(rounds); round++) {
  const first = (round + (process.env.COLD ? 0 : names.length)) % names.length;
  for (const tool of [...names.slice(first), ...names.slice(0, first)]) {
    rmSync(report, { force: true });
    const [command, ...before] = tools[tool];
    const args = [...before, ...(process.env.ONLY ?? '').split(' ').filter(Boolean), ...(recipe.projects ?? []).map((name) => `--project=${name}`), '--retries=0', `--reporter=json${tool === 'playwright' && round === Number(rounds) ? `,${join(import.meta.dirname, 'steps.cjs')}` : ''}`, ...(process.env.SHARD ? [`--shard=${process.env.SHARD}`] : [])];
    const began = Date.now();
    const { stdout, stderr, status } = spawnSync(command, args, { cwd: folder, encoding: 'utf8', maxBuffer: 1 << 30, timeout: 25 * 60_000, killSignal: 'SIGINT', env: { ...testEnv, PLAYWRIGHT_JSON_OUTPUT_NAME: report, STEPS_FILE: resolve('steps.jsonl') } });
    const took = (Date.now() - began) / 1000;
    if (tool === 'everytest' && round <= 1) for (const [, why] of (stdout + stderr).matchAll(/Node goes on with a test file[^\n]*\n((?: {4}[^\n]*\n)+)/g)) console.log(`NODE ${round} ${why.trim().replace(/\s+/g, ' ')}`);
    if (!existsSync(report)) {
      console.log(`ROUND ${round} ${tool}: no report, ended with ${status}\n${(stdout + stderr).slice(-3000)}`);
      continue;
    }
    const json = JSON.parse(readFileSync(report, 'utf8'));
    if (tool === 'everytest' && round === Number(rounds)) {
      console.log(spawnSync(tools.everytest[0], ['profile'], { cwd: folder, env: testEnv, encoding: 'utf8' }).stdout);
      const last = join(folder, '.everytest/last-run.json');
      mine = existsSync(last) ? JSON.parse(readFileSync(last, 'utf8')).tests : [];
      for (const test of mine) {
        if (!test.steps?.length) continue;
        const sums = new Map();
        let end = 0;
        let between = 0;
        for (const { title, start, duration } of test.steps) {
          const name = title.replace(/\d+/g, '#').slice(0, 90);
          const [times, sum] = sums.get(name) ?? [0, 0];
          sums.set(name, [times + 1, sum + duration]);
          between += Math.max(0, start - end);
          end = Math.max(end, start + duration);
        }
        console.log(`STEPS ${test.title}: ${Math.round(test.duration)} ms, between steps ${Math.round(between)} ms`);
        for (const [name, [times, sum]] of [...sums].sort((a, b) => b[1][1] - a[1][1]).slice(0, 15)) console.log(`  ${Math.round(sum)} ms in ${times} x ${name}`);
        const gaps = test.steps.map(({ title, start, duration, location }, at, every) => [Math.round((every[at + 1]?.start ?? test.duration) - start - duration), title.slice(0, 70), location?.line]);
        for (const [gap, title, line] of gaps.sort((a, b) => b[0] - a[0]).slice(0, 10)) console.log(`  ${gap} ms after line ${line} ${title}`);
      }
    }
    const counts = {};
    let sum = 0;
    for (const { spec, name: title } of all(json)) for (const test of spec.tests) {
      const name = `[${test.projectName}] ${title}`;
      const last = test.results.at(-1);
      const verdict = test.status === 'skipped' ? 'skipped' : test.status === 'expected' ? 'passed' : (last?.status ?? 'did not run');
      counts[verdict] = (counts[verdict] ?? 0) + 1;
      sum += last?.duration ?? 0;
      if (round) {
        const seen = verdicts.get(name) ?? verdicts.set(name, each(() => ({}))).get(name);
        seen[tool][verdict] = (seen[tool][verdict] ?? 0) + 1;
        const spent = durations.get(name) ?? durations.set(name, each(() => [])).get(name);
        spent[tool].push(last?.duration ?? 0);
      }
      if (test.status === 'expected' || test.status === 'skipped') continue;
      const said = (last?.errors ?? []).map(({ message }) => (message ?? '').replace(/\x1b\[\d+m/g, '').replace(/\s+/g, ' ').slice(0, 3000)).join(' || ');
      console.log(`WRONG ${round} ${tool} ${name}: ${verdict} ${Math.round(last?.duration ?? 0)} ms at line ${last?.errors?.map(({ location }) => location?.line).join(',')} ${said}`);
    }
    for (const { message } of json.errors ?? []) console.log(`ERROR ${round} ${tool} ${(message ?? '').replace(/\s+/g, ' ').slice(0, 500)}`);
    console.log(`ROUND ${round} ${tool}: ${JSON.stringify(counts)} ${took.toFixed(1)} s, tests themselves ${(sum / 1000).toFixed(1)} s, ended with ${status}`);
    if (round) {
      seconds[tool].push(took);
      inside[tool].push(sum / 1000);
    }
  }
}
for (const tool of names.slice(1)) {
  let same = 0;
  for (const [name, seen] of verdicts) {
    if (JSON.stringify(seen.playwright) === JSON.stringify(seen[tool]) && Object.keys(seen.playwright).length === 1) same++;
    else console.log(`DIFFERENT ${tool} ${name} ${JSON.stringify({ playwright: seen.playwright, [tool]: seen[tool] })}`);
  }
  console.log(`SAME ${tool} ${same} of ${verdicts.size} tests in all ${rounds} rounds`);
}
const more = [...durations].map(([name, spent]) => [name, middle(spent.playwright) ?? 0, middle(spent.everytest) ?? 0]).sort((a, b) => b[2] - b[1] - (a[2] - a[1]));
for (const [name, theirs, ours] of more.slice(0, 15)) if (ours > theirs) console.log(`SLOWER ${name}: ${Math.round(ours)} against ${Math.round(theirs)} ms`);
for (const tool of names) console.log(`TIME ${tool} middle ${middle(seconds[tool])?.toFixed(1)} s of ${seconds[tool].map((one) => one.toFixed(1)).join(', ')}; tests themselves ${middle(inside[tool])?.toFixed(1)} s${process.env.COLD ? ' (one round without a warm-up: no speed)' : ''}`);
if (existsSync('steps.jsonl')) {
  // The same line of the same test in both, added up by what was done there.
  const theirs = new Map(readFileSync('steps.jsonl', 'utf8').trim().split('\n').map((line) => JSON.parse(line)).map((test) => [`${test.file.split('/').at(-1)}:${test.line}`, test]));
  const [both, hooks, alone, total] = [new Map(), new Map(), new Map(), { theirs: 0, ours: 0, tests: 0 }];
  const add = (sums, name, ...times) => sums.set(name, times.map((time, at) => time + (sums.get(name)?.[at] ?? 0)));
  for (const test of mine) {
    const other = theirs.get(/([^/ ]+:\d+) ›/.exec(test.title)?.[1]);
    if (!other || !test.steps?.length) continue;
    total.tests++;
    total.theirs += other.duration;
    total.ours += test.duration;
    const perLine = (steps) => Map.groupBy(steps, ({ line }) => line);
    const [a, b] = [perLine(other.steps.filter(({ line }) => line)), perLine(test.steps.map((step) => ({ ...step, line: step.location?.line })))];
    const sum = (steps) => steps.reduce((all, { duration }) => all + duration, 0);
    for (const { title, line, duration } of other.steps) if (!line) add(hooks, title, duration);
    for (const [line, steps] of b) {
      const name = steps[0].title.replace(/\d+/g, '#').replace(/\(.*\)(?=\.)/, '()').replace(/\('.*'\)/, '()').slice(0, 60);
      if (a.has(line)) add(both, name, 1, sum(a.get(line)), sum(steps));
      else add(alone, name, 1, sum(steps));
    }
  }
  console.log(`BOTH ${total.tests} tests: ${Math.round(total.theirs)} ms in Playwright, ${Math.round(total.ours)} in EveryTest`);
  for (const [name, [times, a, b]] of [...both].sort((x, y) => Math.abs(y[1][2] - y[1][1]) - Math.abs(x[1][2] - x[1][1])).slice(0, 40)) console.log(`LINE ${Math.round(b - a)} ms more in EveryTest, ${Math.round(a)} against ${Math.round(b)}, ${times} x ${name}`);
  for (const [name, [times, ms]] of [...alone].sort((x, y) => y[1][1] - x[1][1]).slice(0, 20)) console.log(`ONLY OURS ${Math.round(ms)} ms, ${times} x ${name}`);
  for (const [name, [ms]] of hooks) console.log(`HOOK of Playwright ${Math.round(ms)} ms ${name}`);
}
// A pipe takes a moment: what is written last was lost with process.exit() alone.
process.stdout.write('', () => process.exit());
