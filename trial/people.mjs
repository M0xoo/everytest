// usage: node people.mjs <recipe.json> <rounds> <everytest>: a project's own suite with Playwright and with EveryTest, in turns, compared test by test
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { cpus } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const [recipeFile, rounds, everytest, older] = process.argv.slice(2);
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
if (process.env.PROBE) run(`node ${import.meta.dirname}/${process.env.PROBE}`, folder);
const report = resolve('report.json');
const all = (suite, titles = []) => [
  ...(suite.specs ?? []).map((spec) => ({ spec, name: [...titles, spec.title].join(' > ') })),
  ...(suite.suites ?? []).flatMap((child) => all(child, [...titles, child.title])),
];
const middle = (list) => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)];
const tools = { playwright: ['playwright', 'test'], everytest: [resolve(everytest), 'check', '--no-session'] };
if (process.env.SHARED) tools['shared browser'] = [...tools.everytest, '--isolate', 'false'];
if (older) tools.before = [resolve(older), 'check', '--no-session'];
const names = Object.keys(tools);
const each = (make) => Object.fromEntries(names.map((name) => [name, make()]));
const [seconds, inside, durations] = [each(() => []), each(() => []), new Map()];
const verdicts = new Map();
const mine = {};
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
    const { stdout, stderr, status } = spawnSync(command, args, { cwd: folder, encoding: 'utf8', maxBuffer: 1 << 30, timeout: 25 * 60_000, killSignal: 'SIGINT', env: { ...testEnv, PLAYWRIGHT_JSON_OUTPUT_NAME: report, STEPS_FILE: resolve('steps.jsonl'), PROBE_TOOL: tool } });
    const took = (Date.now() - began) / 1000;
    if (tool === 'everytest' && round <= 1) for (const [, why] of (stdout + stderr).matchAll(/Node goes on with a test file[^\n]*\n((?: {4}[^\n]*\n)+)/g)) console.log(`NODE ${round} ${why.trim().replace(/\s+/g, ' ')}`);
    if (!existsSync(report)) {
      console.log(`ROUND ${round} ${tool}: no report, ended with ${status}\n${(stdout + stderr).slice(-3000)}`);
      continue;
    }
    const json = JSON.parse(readFileSync(report, 'utf8'));
    if (tool !== 'playwright' && round === Number(rounds)) {
      console.log(`PROFILE ${tool}`);
      console.log(spawnSync(tools.everytest[0], ['profile'], { cwd: folder, env: testEnv, encoding: 'utf8' }).stdout);
      const last = join(folder, '.everytest/last-run.json');
      mine[tool] = existsSync(last) ? JSON.parse(readFileSync(last, 'utf8')).tests : [];
      for (const test of tool === 'everytest' ? mine[tool] : []) {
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
  // What the steps of all tests took, by their kind: Playwright and EveryTest name them in their own ways.
  const kinds = (steps) => {
    const sums = new Map();
    for (const { title, duration } of steps) {
      const kind = /^[a-z.]/.test(title) ? (title.replace(/\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)/g, '()').match(/[\w$]+\(\)(?!.*\(\))/)?.[0] ?? title.slice(0, 40)) : title.replace(/["'`(/].*$/, '').replace(/ (getBy|locator|http).*$/, '').trim();
      const [times, sum] = sums.get(kind) ?? [0, 0];
      sums.set(kind, [times + 1, sum + duration]);
    }
    return [...sums].sort((a, b) => b[1][1] - a[1][1]).slice(0, 25);
  };
  const theirs = readFileSync('steps.jsonl', 'utf8').trim().split('\n').flatMap((line) => JSON.parse(line).steps).filter(({ line }) => line !== 0);
  for (const [tool, steps] of [['playwright', theirs], ...Object.entries(mine).map(([tool, tests]) => [tool, tests.flatMap((test) => test.steps ?? [])])])
    for (const [kind, [times, sum]] of kinds(steps)) console.log(`KIND ${tool}: ${Math.round(sum)} ms in ${times} x ${kind}`);
  // Each moment counts once, for the innermost phase: the one that began last, and of those the shortest.
  const own = new Map();
  for (const step of (mine.everytest ?? []).flatMap((test) => test.steps ?? [])) {
    const action = step.title.replace(/\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)/g, '()').match(/[\w$]+\(\)(?!.*\(\))/)?.[0] ?? step.title.slice(0, 30);
    const phases = (step.phases ?? []).map((phase) => ({ ...phase, end: phase.at + phase.ms }));
    const edges = [...new Set(phases.flatMap(({ at, end }) => [at, end]))].sort((a, b) => a - b);
    const sums = new Map();
    for (let i = 1; i < edges.length; i++) {
      const inner = phases.filter(({ at, end }) => at <= edges[i - 1] && end >= edges[i]).sort((a, b) => b.at - a.at || a.ms - b.ms)[0];
      if (inner) sums.set(inner, (sums.get(inner) ?? 0) + edges[i] - edges[i - 1]);
    }
    const counted = new Map();
    for (const [{ kind, detail }, ms] of sums) counted.set(`${action} ${kind} ${kind === 'notice' ? (detail ?? '') : ''}`, (counted.get(`${action} ${kind} ${kind === 'notice' ? (detail ?? '') : ''}`) ?? 0) + ms);
    for (const [name, ms] of counted) own.set(name, [...(own.get(name) ?? []), ms]);
  }
  const total = (every) => every.reduce((sum, ms) => sum + ms, 0);
  for (const [name, every] of [...own].sort((a, b) => total(b[1]) - total(a[1])).slice(0, 40)) console.log(`OWN ${name}: ${Math.round(total(every))} ms in ${every.length} steps, middle ${middle(every).toFixed(1)}, longest ${Math.max(...every).toFixed(0)}`);
}
// A pipe takes a moment: what is written last was lost with process.exit() alone.
process.stdout.write('', () => process.exit());
