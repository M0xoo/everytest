// usage: node people.mjs <recipe.json> <rounds> <everytest>: a project's own suite with Playwright and with EveryTest, in turns, compared test by test
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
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
const tools = { playwright: ['playwright', 'test'], before: [resolve('built/before/everytest'), 'check', '--no-session'], everytest: [resolve(everytest), 'check', '--no-session'], shared: [resolve(everytest), 'check', '--no-session', '--isolate', 'false'] };
for (const tool of Object.keys(tools)) if (process.env.TOOLS && !process.env.TOOLS.split(' ').includes(tool)) delete tools[tool];
const names = Object.keys(tools);
// The last round is in another order: it must end the same, and its time does not count.
const last = Number(rounds) + 1;
const turns = (round) => {
  if (round === last) return names.filter((name) => name === 'everytest' || name === 'shared');
  const order = names.map((_, at) => names[(at + round) % names.length]);
  return round % 2 ? order.reverse() : order;
};
const seconds = { playwright: [], before: [], everytest: [], shared: [] };
const inside = { playwright: [], before: [], everytest: [], shared: [] };
const verdicts = new Map();
console.log(`MACHINE ${cpus().length} x ${cpus()[0].model}`);
for (const tool of Object.keys(tools)) console.log(`VERSION ${spawnSync(tools[tool][0], ['--version'], { cwd: folder, env, encoding: 'utf8' }).stdout.trim()}`);
// The first round warms the project's own server and its caches, and does not count.
for (let round = 0; round <= last; round++) {
  for (const tool of turns(round)) {
    rmSync(report, { force: true });
    const [command, ...before] = tools[tool];
    const args = [...before, ...(process.env.ONLY ?? '').split(' ').filter(Boolean), ...(recipe.projects ?? []).map((name) => `--project=${name}`), '--retries=0', '--reporter=json', ...(round === last ? ['--shuffle=7'] : []), ...(process.env.SHARD ? [`--shard=${process.env.SHARD}`] : []), ...(process.env.LIST ? ['--list'] : [])];
    const began = Date.now();
    const { stdout, stderr, status } = spawnSync(command, args, { cwd: folder, encoding: 'utf8', maxBuffer: 1 << 30, timeout: 50 * 60_000, killSignal: 'SIGINT', env: { ...testEnv, PLAYWRIGHT_JSON_OUTPUT_NAME: report } });
    const took = (Date.now() - began) / 1000;
    for (const [said, times] of Object.entries(Object.groupBy([...stderr.matchAll(/Node goes on with.*\n((?: {4}.*\n)+)/g)].map(([, why]) => why.trim()), (why) => why))) console.log(`NODE ${round} ${tool} ${times.length} x ${said.replace(/\s+/g, ' ')}`);
    for (const [said] of stderr.matchAll(/^ *Node runs .*\n(?: {4}.*\n)*/gm)) console.log(`WHOLE ${round} ${tool} ${said}`);
    if (!existsSync(report)) {
      console.log(`ROUND ${round} ${tool}: no report, ended with ${status}\n${(stdout + stderr).slice(-3000)}`);
      continue;
    }
    cpSync(report, resolve(`reports/${round}-${tool}.json`));
    const json = JSON.parse(readFileSync(report, 'utf8'));
    const counts = {};
    let sum = 0;
    for (const { spec, name: title } of all(json)) for (const test of spec.tests) {
      const name = `[${test.projectName}] ${title}`;
      const last = test.results.at(-1);
      const verdict = test.status === 'skipped' ? 'skipped' : test.status === 'expected' ? 'passed' : (last?.status ?? 'did not run');
      counts[verdict] = (counts[verdict] ?? 0) + 1;
      sum += last?.duration ?? 0;
      if (round) {
        const seen = verdicts.get(name) ?? verdicts.set(name, { playwright: {}, before: {}, everytest: {}, shared: {} }).get(name);
        seen[tool][verdict] = (seen[tool][verdict] ?? 0) + 1;
      }
      if (test.status === 'expected' || test.status === 'skipped') continue;
      const said = (last?.errors ?? []).map(({ message }) => (message ?? '').replace(/\x1b\[\d+m/g, '').replace(/\s+/g, ' ').slice(0, 500)).join(' || ');
      console.log(`WRONG ${round} ${tool} ${name}: ${verdict} ${Math.round(last?.duration ?? 0)} ms at line ${last?.errors?.map(({ location }) => location?.line).join(',')} ${said}`);
    }
    for (const { message } of json.errors ?? []) console.log(`ERROR ${round} ${tool} ${(message ?? '').replace(/\s+/g, ' ').slice(0, 500)}`);
    console.log(`ROUND ${round} ${tool}: ${JSON.stringify(counts)} ${took.toFixed(1)} s, tests themselves ${(sum / 1000).toFixed(1)} s, ended with ${status}`);
    if (round && round !== last) {
      seconds[tool].push(took);
      inside[tool].push(sum / 1000);
    }
  }
}
let same = 0;
for (const [name, seen] of verdicts) {
  const ends = names.map((tool) => Object.keys(seen[tool]).join());
  if (new Set(ends).size === 1 && !ends[0].includes(',')) same++;
  else console.log(`DIFFERENT ${name} ${JSON.stringify(seen)}`);
}
console.log(`SAME ${same} of ${verdicts.size} tests in all ${rounds} rounds`);
for (const tool of Object.keys(tools)) console.log(`TIME ${tool} middle ${middle(seconds[tool])?.toFixed(1)} s of ${seconds[tool].map((one) => one.toFixed(1)).join(', ')}; tests themselves ${middle(inside[tool])?.toFixed(1)} s`);
process.exit();
