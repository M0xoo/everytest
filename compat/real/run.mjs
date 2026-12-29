// Runs the suite of one real project with Playwright and with EveryTest, and writes down every test they judge differently.
// usage: node run.mjs <recipe.json> <folder to work in> <everytest binary> <folder for results> [1,2,4|time]
// With numbers of workers at the end it only compares how both use the machine with each of them, and with `time` it only
// tells the app's time from the tool's, see ../time/README.md.
// It runs code of other people, so it belongs on a machine that is thrown away.
import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, readlinkSync, rmSync, writeFileSync } from 'node:fs';
import { cpus, loadavg } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { read } from '../playwright/conformance/report.mjs';
import { split } from '../time/split.mjs';
import { failures, flip, isClean, judge, listed, sameRequests } from './judge.mjs';

const [recipeFile, work, everytest, results] = process.argv.slice(2, 6).map((path) => resolve(path));
const splitsTime = process.argv[6] === 'time';
const workerCounts = splitsTime ? [] : (process.argv[6]?.split(',') ?? []);
const recipe = JSON.parse(readFileSync(recipeFile, 'utf8'));
const name = basename(recipeFile, '.json');
const checkout = join(work, name);
const folder = join(checkout, recipe.folder ?? '');
const environment = { ...process.env, CI: '1', NO_COLOR: '1', FORCE_COLOR: '0', COREPACK_ENABLE_DOWNLOAD_PROMPT: '0', ...recipe.env };
// What `npx` and `npm run` do: programs of the project are found by their names.
const programs = [];
for (let at = folder; at.startsWith(checkout); at = dirname(at)) programs.push(join(at, 'node_modules/.bin'));
environment.PATH = [...programs, environment.PATH].join(':');
const minutes = 60_000;
mkdirSync(results, { recursive: true });
mkdirSync(work, { recursive: true });

const found = { name, repo: recipe.repo, commit: recipe.commit, useCases: recipe.useCases, processors: cpus().length, rounds: [] };
const save = () => writeFileSync(join(results, `${name}.json`), JSON.stringify(found, null, 1));
const stop = (problem) => {
  found.problem = problem;
  save();
  console.log(`${name}: ${problem}`);
  process.exit(1);
};

/** Every new process on a machine that is thrown away is ours. Elsewhere others work too, so there we look for none. */
const processes = () => {
  if (process.platform !== 'linux') return new Map();
  const lines = spawnSync('ps', ['-eo', 'pid=,ppid=,args='], { encoding: 'utf8' }).stdout.split('\n');
  return new Map(lines.map((line) => line.trim().match(/^(\d+)\s+\d+\s+(.*)$/)).filter(Boolean).map(([, pid, args]) => [pid, args]));
};

/** How busy the processors were and how much memory was needed at most, all programs together. Only on Linux. */
function watch() {
  if (process.platform !== 'linux') return () => ({});
  const times = () => readFileSync('/proc/stat', 'utf8').split('\n')[0].trim().split(/\s+/).slice(1, 9).map(Number);
  const free = () => Number(/MemAvailable:\s+(\d+)/.exec(readFileSync('/proc/meminfo', 'utf8'))[1]) / 1024;
  const [before, most] = [times(), free()];
  let least = most;
  const timer = setInterval(() => (least = Math.min(least, free())), 250);
  return () => {
    clearInterval(timer);
    const spent = times().map((time, at) => time - before[at]);
    const all = spent.reduce((sum, time) => sum + time, 0);
    return { busy: Math.round((100 * (all - spent[3] - spent[4])) / all), memory: Math.round(most - least) };
  };
}

/** The program of the browser that is started while `work` goes on, with its version. */
async function browserDuring(work) {
  let program;
  const timer = setInterval(() => {
    for (const [pid, args] of program ? [] : processes()) {
      if (!args.includes('--remote-debugging-pipe') || args.includes('--type=')) continue;
      try {
        const path = readlinkSync(`/proc/${pid}/exe`);
        if (/chrom|headless/.test(basename(path))) program = path;
      } catch {}
    }
  }, 50);
  await work();
  clearInterval(timer);
  if (!program) return null;
  const said = spawnSync(program, ['--version'], { encoding: 'utf8' }).stdout ?? '';
  return `${basename(program)} ${said.match(/\d+(\.\d+)+/)?.[0] ?? 'of an unknown version'}`;
}

/** Runs a command, ends whatever it leaves behind, and says what that was. */
const run = (command, args, { cwd = folder, env = {}, limit = 10 * minutes, log } = {}) =>
  new Promise((done) => {
    const before = processes();
    const began = performance.now();
    const child = spawn(command, args, { cwd, env: { ...environment, ...env }, detached: true, stdio: ['ignore', 'pipe', 'pipe'] });
    let output = '';
    let timedOut = false;
    child.stdout.on('data', (data) => (output += data));
    child.stderr.on('data', (data) => (output += data));
    const timer = setTimeout(() => {
      timedOut = true;
      try {
        process.kill(-child.pid, 'SIGKILL');
      } catch {}
    }, limit);
    child.on('error', (error) => (output += error));
    child.on('exit', async (code) => {
      const seconds = (performance.now() - began) / 1000;
      clearTimeout(timer);
      await new Promise((resume) => setTimeout(resume, 1000));
      const names = (ending) => readdirSync(env.TIME_FOLDER).filter((file) => file.endsWith(ending)).length;
      for (let tries = 0; env.TIME_FOLDER && names('.done') < names('.said') && tries < 60; tries++) await new Promise((resume) => setTimeout(resume, 500));
      const left = [...processes()].filter(([pid, args]) => !before.has(pid) && !/^(ps |\[)|<defunct>/.test(args));
      for (const [pid] of left) spawnSync('kill', ['-9', pid]);
      if (log) writeFileSync(join(results, `${name}.${log}.txt`), output);
      done({ code, output, seconds, timedOut, left: left.map(([, args]) => args.slice(0, 160)) });
    });
  });

const shell = async (command, cwd, log) => {
  console.log(`$ ${command}`);
  const { code, output, seconds, timedOut } = await run('bash', ['-eo', 'pipefail', '-c', command], { cwd, log, limit: 15 * minutes });
  if (code !== 0) stop(`\`${command}\` ${timedOut ? 'took too long' : `ended with ${code}`}\n${output.slice(-3000)}`);
  console.log(`  ${seconds.toFixed(0)}s`);
};

const steps = (value) => [value ?? []].flat();
const source = recipe.repo.includes('://') ? recipe.repo : `https://github.com/${recipe.repo}`;
await shell(
  `git init -q '${checkout}' && cd '${checkout}' && git fetch -q --depth 1 '${source}' ${recipe.commit} && git checkout -q FETCH_HEAD`,
  work,
);
for (const [index, command] of steps(recipe.install).entries()) await shell(command, folder, `install-${index}`);

const playwright = (() => {
  const found = programs.map((folder) => join(folder, 'playwright')).find(existsSync);
  return found ?? stop('the project has no Playwright after its installation');
})();
found.playwright = spawnSync(playwright, ['--version'], { cwd: folder, encoding: 'utf8', env: environment }).stdout.trim();
await shell(`'${playwright}' install ${recipe.browsers ?? 'chromium'}`, folder);

const requestsFile = join(work, `${name}.requests`);
const hearsRequests = { REQUESTS_FILE: requestsFile, NODE_OPTIONS: `${environment.NODE_OPTIONS ?? ''} --require ${resolve(import.meta.dirname, 'requests.cjs')}`.trim() };

// Servers the project starts by hand before its tests stay up for all rounds.
for (const { command, url } of steps(recipe.start)) {
  console.log(`$ ${command} &`);
  spawn('bash', ['-c', command], { cwd: folder, env: { ...environment, ...hearsRequests }, stdio: 'ignore' });
  const until = Date.now() + 3 * minutes;
  while (!(await fetch(url).then(() => true, () => false))) {
    if (Date.now() > until) stop(`\`${command}\` did not answer at ${url}`);
    await new Promise((resume) => setTimeout(resume, 250));
  }
}

const config = recipe.config ? ['-c', recipe.config] : [];
const projects = steps(recipe.projects).flatMap((project) => ['--project', project]);
const tools = {
  playwright: [playwright, 'test'],
  everytest: [everytest, 'check'],
};
const once = async (tool, tests, log, extra = [], more = {}) => {
  for (const command of steps(recipe.reset)) await shell(command, folder);
  const report = join(results, `${name}.${log}.json`);
  rmSync(report, { force: true });
  const [command, verb] = tools[tool];
  const args = [verb, ...tests, ...config, ...projects, '--retries', '0', '--reporter', 'json', ...steps(recipe.options), ...extra];
  const env = { PLAYWRIGHT_JSON_OUTPUT_NAME: report, PLAYWRIGHT_JSON_OUTPUT_FILE: report, ...more };
  const [first, ...rest] = [...steps(recipe.wrap), command, ...args];
  const watched = watch();
  const ran = await run(first, rest, { env, log, limit: (recipe.minutes ?? 8) * minutes });
  const machine = watched();
  const text = existsSync(report) ? readFileSync(report, 'utf8') : '';
  let tests_ = new Map();
  let problem = ran.timedOut ? 'took too long' : undefined;
  try {
    tests_ = read(JSON.parse(text));
  } catch {
    problem ??= `no report\n${ran.output.slice(-3000)}`;
  }
  // every step with its time, to look at later where a run spent it
  const lastRun = resolve(folder, dirname(recipe.config ?? '.'), '.everytest/last-run.json');
  if (tool === 'everytest' && existsSync(lastRun)) copyFileSync(lastRun, join(results, `${name}.${log}.steps.json`));
  const load = loadavg()[0];
  console.log(`${log}: ${tests_.size} tests in ${ran.seconds.toFixed(1)}s, load ${load.toFixed(1)}, ${tests_.together ?? 0} at the same time, processors ${machine.busy ?? '?'} % busy, ${machine.memory ?? '?'} MB${problem ? `, ${problem}` : ''}`);
  return { tool, seconds: ran.seconds, load, ...machine, tests: tests_, problem, left: ran.left, output: ran.output };
};

// What both find in all of the suite, which costs little and covers the tests that are too many to run.
const all = [...config, ...projects];
const list = join(results, `${name}.list-playwright.json`);
const [theirs, mine, native] = [
  await run(playwright, ['test', '--list', '--reporter=json', ...all], { log: 'list-playwright', env: { PLAYWRIGHT_JSON_OUTPUT_NAME: list, PLAYWRIGHT_JSON_OUTPUT_FILE: list } }),
  await run(everytest, ['check', '--list', ...all], { log: 'list-everytest' }),
  await run(everytest, ['check', '--list', ...all], { log: 'list-native', env: { EVERYTEST_RUNTIME: 'native' } }),
];
if (!existsSync(list)) stop(`Playwright does not list its tests\n${theirs.output.slice(-3000)}`);
const expected = read(JSON.parse(readFileSync(list, 'utf8')));
found.list = listed(expected, mine.output, native.output, resolve(folder, dirname(recipe.config ?? '.')));
save();
// times of different tests say nothing
if (found.list.differ.length) stop(`Playwright lists ${found.list.playwright} tests, EveryTest ${found.list.everytest}`);

const rounds = recipe.rounds ?? 3;
const tests = steps(recipe.tests);

// The tools may choose different builds of the same browser, and these differ in speed. This round does not count.
const places = [...expected.values()].map(({ file, line }) => `${file.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}:${line}`);
const some = places.filter((_, at) => at % Math.ceil(places.length / 5) === 0);
found.browsers = {};
for (const tool of ['playwright', 'everytest']) found.browsers[tool] = await browserDuring(() => once(tool, some, `browser-${tool}`));
save();
const usage = (rounds, judged) => rounds.map((round) => ({ ...measured(round), clean: isClean(judged, round) }));
const measured = ({ seconds, busy, memory, tests }) => ({ seconds: Number(seconds.toFixed(2)), busy, memory, together: tests.together ?? 0 });

if (workerCounts.length) {
  const all = workerCounts.map((workers) => ({ workers, playwright: [], everytest: [] }));
  for (let round = 1; round <= rounds; round++) {
    for (const ran of round % 2 ? all : all.toReversed()) {
      for (const tool of round % 2 ? ['playwright', 'everytest'] : ['everytest', 'playwright']) {
        ran[tool].push(await once(tool, tests, `${tool}-w${ran.workers}-${round}`, ['--workers', ran.workers]));
      }
    }
    found.workers = all.map(({ workers, playwright, everytest }) => {
      const judged = judge(playwright, everytest);
      const { counts, differences, unsteady } = judged;
      return { workers, counts, differences, unsteady, usage: { playwright: usage(playwright, judged), everytest: usage(everytest, judged) } };
    });
    save();
  }
  process.exit(0);
}

const middle = (list) => {
  const sorted = [...list].sort((a, b) => a - b);
  return (sorted[(sorted.length - 1) >> 1] + sorted[sorted.length >> 1]) / 2;
};

if (splitsTime) {
  await shell(`'${process.execPath}' '${resolve(import.meta.dirname, '../time/relay.mjs')}' install`, folder);
  const whole = { playwright: [], everytest: [] };
  for (let round = 1; round <= rounds; round++) {
    for (const tool of round % 2 ? ['playwright', 'everytest'] : ['everytest', 'playwright']) {
      // recording takes time itself, so the totals are of runs without it
      for (const kind of ['plain', 'recorded']) {
        const kept = join(work, 'time', kind, `${tool}-${round}`);
        mkdirSync(kept, { recursive: true });
        const extra = ['--workers', '1', ...(tool === 'everytest' ? ['--no-session'] : [])];
        const ran = await once(tool, tests, `${tool}-${kind}-${round}`, extra, kind === 'recorded' ? { TIME_FOLDER: kept } : {});
        if (ran.problem) stop(`${tool}, ${kind}: ${ran.problem}`);
        copyFileSync(join(results, `${name}.${tool}-${kind}-${round}.json`), join(kept, 'report.json'));
        if (kind === 'plain') whole[tool].push(ran.seconds);
      }
    }
  }
  const [plain, recorded] = [await split(join(work, 'time/plain')), await split(join(work, 'time/recorded'))];
  const both = ['playwright', 'everytest'];
  const passes = (test) => both.every((tool) => test?.rounds[tool]?.length === rounds && test.rounds[tool].every(({ passed }) => passed));
  const time = { tests: 0, left: 0, app: 0, playwright: 0, everytest: 0, whole: { playwright: middle(whole.playwright), everytest: middle(whole.everytest) } };
  for (const [title, test] of plain) {
    if (!passes(test) || !passes(recorded.get(title))) {
      time.left++;
      continue;
    }
    const totals = both.map((tool) => middle(test.rounds[tool].map(({ total }) => total)));
    time.tests++;
    time.app += Math.min(...totals, ...both.map((tool) => middle(recorded.get(title).rounds[tool].map(({ app }) => app))));
    both.forEach((tool, at) => (time[tool] += totals[at]));
  }
  found.time = time;
  save();
  process.exit(0);
}

const ran = { playwright: [], everytest: [] };
for (let round = 1; round <= rounds; round++) {
  for (const tool of round % 2 ? ['playwright', 'everytest'] : ['everytest', 'playwright']) {
    ran[tool].push(await once(tool, tests, `${tool}-${round}`));
  }
}
const seconds = (tool) => ran[tool].map((round) => Number(round.seconds.toFixed(2)));
found.seconds = { playwright: seconds('playwright'), everytest: seconds('everytest') };
const passed = (tool) => ran[tool].map((round) => [...round.tests.values()].filter(({ verdict }) => verdict === 'passed').length);
found.passed = { playwright: passed('playwright'), everytest: passed('everytest') };
found.load = [...ran.playwright, ...ran.everytest].map((round) => Number(round.load.toFixed(1)));
found.left = { playwright: ran.playwright.flatMap((round) => round.left), everytest: ran.everytest.flatMap((round) => round.left) };
found.problems = Object.entries(ran).flatMap(([tool, all]) => all.flatMap((round, at) => (round.problem ? [`${tool} ${at + 1}: ${round.problem}`] : [])));
const judged = judge(ran.playwright, ran.everytest);
Object.assign(found, judged);
found.usage = { playwright: usage(ran.playwright, judged), everytest: usage(ran.everytest, judged) };
found.node = {
  ...found.list.node,
  during: [...new Set(ran.everytest.flatMap((round) => [...round.output.matchAll(/Node goes on with a test file.*\n((?: {4}.*\n)+)/g)].map((match) => match[1].trim())))],
};
save();

// A suite that stops after some failures leaves the others unseen.
if (ran.playwright[0].tests.maxFailures) {
  const [theirs, mine] = [await once('playwright', tests, 'unstopped-playwright', ['--max-failures', '0']), await once('everytest', tests, 'unstopped-everytest', ['--max-failures', '0'])];
  const { counts, differences } = judge([theirs], [mine]);
  found.unstopped = { counts, differences };
  save();
}

// What the tests leave behind, told by the project's own servers. Rounds of their own, as listening takes time.
const heard = [];
for (const [at, tool] of ['playwright', 'everytest', 'playwright'].entries()) heard.push(await once(tool, tests, `requests-${tool}-${at + 1}`, ['--workers', '1'], hearsRequests));
const requests = existsSync(requestsFile) ? readFileSync(requestsFile, 'utf8').trim().split('\n').filter(Boolean).map((line) => JSON.parse(line)) : [];
if (requests.length) copyFileSync(requestsFile, join(results, `${name}.requests.jsonl`));
found.requests = sameRequests([heard[0], heard[2]], heard[1], requests);
found.effect = found.requests.compared ? !found.requests.differences.length : null;
save();

// Tests that pass are turned around in one place each: both have to see that they fail now.
const planted = flip(found.steady, found.dependencies, (file) => join(found.root ?? folder, file), recipe.flips ?? 5);
if (planted.length) {
  const only = planted.map(({ file, line }) => `${file.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}:${line}`);
  const broken = [await once('playwright', only, 'flipped-playwright'), await once('everytest', only, 'flipped-everytest')];
  found.flipped = failures(planted, broken[0], broken[1]);
}
delete found.steady;
save();
console.log(JSON.stringify({ ...found, useCases: undefined }, null, 1));
process.exit(0);
