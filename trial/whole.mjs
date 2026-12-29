// Whole runs of a project with both tools in turn, from the start of the command to its end, by the clock of this script.
// usage: whole.mjs <project> <work folder> <everytest> <results> <rounds> <rounds with the server's start>
import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, openSync, closeSync, readFileSync, readdirSync, readlinkSync, rmSync, writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { dirname, join, resolve } from 'node:path';
const [name, work_, everytest_, results_, rounds, cold] = process.argv.slice(2);
const [work, everytest, results] = [work_, everytest_, results_].map((path) => resolve(path));
const recipe = JSON.parse(readFileSync(join(import.meta.dirname, '../compat/real/projects', `${name}.json`), 'utf8'));
const checkout = join(work, name), folder = join(checkout, recipe.folder ?? '');
mkdirSync(checkout, { recursive: true });
mkdirSync(results, { recursive: true });
const programs = [];
for (let at = folder; at.startsWith(checkout); at = dirname(at)) programs.push(join(at, 'node_modules/.bin'));
const env = { ...process.env, NO_COLOR: '1', COREPACK_ENABLE_DOWNLOAD_PROMPT: '0', PATH: [...programs, process.env.PATH].join(':') };
delete env.CI; // a server that is there already is then used
const shell = (command, cwd) => {
  const { status, stdout, stderr } = spawnSync('bash', ['-eo', 'pipefail', '-c', command], { cwd, env: { ...env, CI: '1' }, encoding: 'utf8', maxBuffer: 1e9 });
  if (status !== 0) throw new Error(`${command}\n${(stdout + stderr).slice(-3000)}`);
};
shell(`git init -q . && git fetch -q --depth 1 https://github.com/${recipe.repo} ${recipe.commit} && git checkout -q FETCH_HEAD`, checkout);
for (const command of recipe.install) shell(command, folder);
const playwright = programs.map((path) => join(path, 'playwright')).find(existsSync);
shell(`'${playwright}' install chromium`, folder);
const servers = {
  quill: ['npx webpack serve --config test/e2e/__dev_server__/webpack.config.cjs --env port=9001', 'https://127.0.0.1:9001'],
  'epic-stack': ['PORT=3000 CI=1 PLAYWRIGHT_TEST_BASE_URL=http://localhost:3000 npm run start:mocks', 'http://127.0.0.1:3000'],
};
const [command, url] = servers[name];
const pause = (ms) => new Promise((resume) => setTimeout(resume, ms));
const answers = () => spawnSync('curl', ['-sk', '-o', '/dev/null', url]).status === 0;
const serve = async () => {
  const began = performance.now();
  const server = spawn('bash', ['-c', command], { cwd: folder, env, stdio: 'ignore', detached: true });
  for (let tries = 0; !answers(); tries++) { if (tries > 1200) throw new Error('no server'); await pause(100); }
  return { server, took: performance.now() - began };
};
const browsers = () => readdirSync('/proc').filter((at) => /^\d+$/.test(at)).flatMap((at) => { try { const file = readlinkSync(`/proc/${at}/exe`); return /chrom|headless_shell/i.test(file) ? [file.split('/').slice(-3).join('/')] : []; } catch { return []; } });
const all = [];
const once = async (tool, workers, kind, round) => {
  const report = join(results, 'report.json'), said = join(results, 'said.txt');
  rmSync(report, { force: true });
  const args = [...(recipe.projects ? ['--project', recipe.projects[0]] : []), '--retries', '0', ...(workers ? ['--workers', workers] : []), '--reporter', 'json'];
  const [program, ...first] = tool === 'playwright' ? [playwright, 'test'] : [everytest, 'check', '--no-session'];
  const out = openSync(said, 'w');
  const wall = Date.now(), began = performance.now();
  const child = spawn(program, [...first, ...args], { cwd: folder, stdio: ['ignore', out, out], env: { ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: report, PLAYWRIGHT_JSON_OUTPUT_FILE: report } });
  const used = new Set();
  const look = setInterval(() => browsers().forEach((one) => used.add(one)), 2000);
  const code = await new Promise((resume) => child.on('exit', resume));
  const whole = performance.now() - began;
  clearInterval(look);
  closeSync(out);
  while (browsers().length && performance.now() - began - whole < 30_000) await pause(20);
  const gone = performance.now() - began - whole;
  if (!existsSync(report)) throw new Error(`${tool}: no report, ${code}\n${readFileSync(said, 'utf8').slice(-3000)}`);
  const told = JSON.parse(readFileSync(report, 'utf8'));
  copyFileSync(report, join(results, `${kind}.${tool}.${round}.report.json`));
  const tests = {};
  let from = Infinity, to = 0, sum = 0;
  const visit = (suite, path) => {
    for (const spec of suite.specs ?? []) for (const test of spec.tests) {
      const last = test.results.at(-1), at = Date.parse(last.startTime);
      tests[`${path} ${spec.title}:${spec.line}`] = { status: last.status, ms: last.duration };
      from = Math.min(from, at); to = Math.max(to, at + last.duration); sum += last.duration;
    }
    for (const child of suite.suites ?? []) visit(child, `${path} ${child.title}`);
  };
  for (const suite of told.suites) visit(suite, '');
  all.push({ kind, round, tool, code, whole, gone, before: from - wall, during: to - from, after: wall + whole - to, sum, workers: told.config?.metadata?.actualWorkers ?? told.config?.workers, says: told.stats.duration, tests, used: [...used] });
  writeFileSync(join(results, 'whole.json'), JSON.stringify(all));
};
const tools = ['playwright', 'everytest'];
const turns = async (kind, workers, count, around) => {
  for (let round = 0; round <= count; round++) for (let at = 0; at < 2; at++) {
    const tool = tools[(at + round) % 2];
    await around(() => once(tool, workers, kind, round));
  }
};
const { server, took } = await serve();
const plain = (run) => run();
await turns('one worker', '1', Number(rounds), plain);
await turns("the project's own workers", undefined, Number(rounds), plain);
process.kill(-server.pid, 'SIGKILL');
const starts = [took];
const quiet = async () => { for (let tries = 0; answers(); tries++) { if (tries > 300) throw new Error('the server stays'); await pause(100); } };
await quiet();
for (let n = 0; n < 4; n++) { const one = await serve(); starts.push(one.took); process.kill(-one.server.pid, 'SIGKILL'); await quiet(); }
if (Number(cold)) await turns('one worker, the tool starts the server', '1', Number(cold), async (run) => { await run(); await quiet(); });
const sorted = (list) => [...list].sort((a, b) => a - b);
const middle = (list) => { const l = sorted(list); return (l[(l.length - 1) >> 1] + l[l.length >> 1]) / 2; };
const seconds = (ms) => (ms / 1000).toFixed(2);
console.log(`## ${name}\n\n${cpus()[0].model}, ${cpus().length} processors. Whole runs in turn, no recorder, retries off, JSON report, EveryTest without its background session. Round 0 warms up and does not count. Seconds, middle of the rounds (lowest to highest).\n`);
console.log(`The project's server alone, from its start to its first answer: ${starts.map(seconds).join(', ')}\n`);
console.log('| run | tool | workers | whole run | start to the first test | first test to the last one\'s end | from there to the end of the command | browser still there after it | tests added up | says itself | failed |\n|---|---|---|---|---|---|---|---|---|---|---|');
for (const kind of new Set(all.map((one) => one.kind))) for (const tool of tools) {
  const runs = all.filter((one) => one.kind === kind && one.tool === tool && one.round > 0);
  const of = (key) => middle(runs.map((one) => one[key])), whole = sorted(runs.map((one) => one.whole));
  const failed = runs.map((one) => Object.values(one.tests).filter((test) => test.status !== 'passed' && test.status !== 'skipped').length);
  console.log(`| ${kind}, ${runs.length} rounds | ${tool} | ${[...new Set(runs.map((one) => one.workers))]} | ${seconds(of('whole'))} (${seconds(whole[0])} to ${seconds(whole.at(-1))}) | ${seconds(of('before'))} | ${seconds(of('during'))} | ${seconds(of('after'))} | ${seconds(of('gone'))} | ${seconds(of('sum'))} | ${seconds(of('says'))} | ${failed.join(' ')} |`);
}
console.log(`\nBrowsers seen: ${tools.map((tool) => `${tool} ${[...new Set(all.filter((one) => one.tool === tool).flatMap((one) => one.used))].join(', ')}`).join('; ')}`);
for (const tool of tools) for (const [title, count] of Object.entries(all.filter((one) => one.tool === tool && one.round > 0).flatMap((one) => Object.entries(one.tests)).filter(([, test]) => test.status !== 'passed' && test.status !== 'skipped').reduce((sums, [title]) => ({ ...sums, [title]: (sums[title] ?? 0) + 1 }), {}))) console.log(`\nfailed with ${tool}, ${count} times: ${title}`);
process.exit(0);
