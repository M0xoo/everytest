// usage: node measure.mjs <project> <work> <everytest> <results> <rounds> <variants|timeline> <test files...>
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
const [name, work_, everytest_, results_, rounds, mode, ...files] = process.argv.slice(2);
const [work, everytest, results] = [work_, everytest_, results_].map((path) => resolve(path));
const recipe = JSON.parse(readFileSync(join(import.meta.dirname, '../compat/real/projects', `${name}.json`), 'utf8'));
const checkout = join(work, name), folder = join(checkout, recipe.folder ?? '');
mkdirSync(checkout, { recursive: true }); mkdirSync(results, { recursive: true });
const programs = [];
for (let at = folder; at.startsWith(checkout); at = dirname(at)) programs.push(join(at, 'node_modules/.bin'));
const env = { ...process.env, NO_COLOR: '1', COREPACK_ENABLE_DOWNLOAD_PROMPT: '0', PATH: [...programs, process.env.PATH].join(':') };
delete env.CI; // the server then stays between runs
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
  tiptap: ['vp -C demos run start:e2e', 'http://127.0.0.1:4080'],
  'epic-stack': ['PORT=3000 CI=1 npm run start:mocks', 'http://127.0.0.1:3000'],
};
const [command, url] = servers[name];
const server = spawn('bash', ['-c', command], { cwd: folder, env, stdio: 'ignore', detached: true });
for (let tries = 0; spawnSync('curl', ['-sk', '-o', '/dev/null', url]).status !== 0; tries++) {
  if (tries > 600) throw new Error('no server');
  await new Promise((resume) => setTimeout(resume, 200));
}
const middle = (list) => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)];
const FLAG = { shm: 1, shm_later: 1, shm_before: 1,  };
const VARIANTS = {
  shm: '', shm_later: 'spare_early,dispose_early', shm_before: 'owner_spares,batch',
  playwright: null, everytest: '', all_names: 'names', idle: 'idle', idle_period: 'idle_period', drawn: 'drawn', warm_up: 'warm_up', fonts: 'fonts', spares: 'spares', observer: 'observer', owner_spares: 'owner_spares', batch: 'batch', spare_later: 'spare_early', dispose_later: 'dispose_early', both_later: 'spare_early,dispose_early', no_warm_up_later: 'spare_early,dispose_early,warm_up', before: 'owner_spares,batch', all: 'idle,drawn,warm_up,fonts,observer',
};
const calls = (log) => {
  const open = {}, took = {};
  for (const line of readFileSync(log, 'utf8').split('\n')) {
    const [at, kind, number, name] = line.split(' ', 4);
    if (kind === '(') open[number] = [name, Number(at)];
    if (kind === ')' && open[number]) (took[open[number][0]] ??= []).push((Number(at) - open[number][1]) / 1000);
  }
  return { open: middle(took.open ?? []), goto: middle(took.goto ?? []) };
};
const once = (variant, more = {}, only = files, workers = name === 'tiptap' ? '2' : '1') => {
  const report = join(results, 'report.json'), bridge = join(results, `${variant}.bridge.log`);
  rmSync(bridge, { force: true });
  rmSync(report, { force: true });
  const off = VARIANTS[variant], log = join(results, 'calls.log');
  rmSync(log, { force: true });
  const [program, verb] = off === null ? [playwright, 'test'] : [everytest, 'check'];
  const began = performance.now();
  const ran = spawnSync(program, [verb, ...only, ...(recipe.projects ? ['--project', recipe.projects[0]] : []), '--retries', '0', '--workers', workers, '--reporter', 'json', ...(process.env.GREP ? ['--grep', process.env.GREP] : []), ...(off === null ? [] : ['--no-session'])], {
    cwd: folder, encoding: 'utf8', maxBuffer: 1e9, env: { ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: report, PLAYWRIGHT_JSON_OUTPUT_FILE: report, EVERYTEST_BRIDGE_LOG: bridge, EVERYTEST_WITHOUT: off ?? '', EVERYTEST_CHROMIUM_FLAGS: FLAG[variant] ? '--disable-dev-shm-usage' : '', ...(off === null || mode === 'timeline' ? {} : { EVERYTEST_PROTOCOL_LOG: log }), ...more },
  });
  const whole = performance.now() - began, tests = {};
  const visit = (suite, path) => {
    for (const spec of suite.specs ?? []) {
      const [r] = spec.tests[0].results;
      tests[`${path} ${spec.title}:${spec.line}`] = { ms: r.duration, start: r.startTime, ok: r.status === 'passed', error: r.error?.message };
    }
    for (const child of suite.suites ?? []) visit(child, `${path} ${child.title}`);
  };
  if (!existsSync(report)) throw new Error(`${variant}: no report\n${(ran.stdout + ran.stderr).slice(-3000)}`);
  for (const suite of JSON.parse(readFileSync(report, 'utf8')).suites) visit(suite, '');
  return { variant, whole, tests, calls: off === null || mode === 'timeline' ? {} : calls(log) };
};
once('playwright'); once('everytest'); // warm up
if (mode === 'timeline') {
  for (let round = 1; round <= Number(rounds); round++) {
    const theirs = once('playwright', { DEBUG: 'pw:protocol', DEBUG_FILE: join(results, `${name}.playwright-${round}.log`), DEBUG_COLORS: '0' }, files, '1');
    const ours = once('everytest', { EVERYTEST_PROTOCOL_LOG: join(results, `${name}.everytest-${round}.log`) }, files, '1');
    writeFileSync(join(results, `${name}.timeline-${round}.json`), JSON.stringify([theirs, ours], null, 1));
  }
} else {
  const variants = mode.split(','), ran = [];
  for (let round = 0; round < Number(rounds); round++) {
    for (let at = 0; at < variants.length; at++) ran.push(once(variants[(at + round) % variants.length]));
    writeFileSync(join(results, `${name}.rounds.json`), JSON.stringify(ran));
  }
  const steady = ({ tests }, title) => tests[title]?.ok;
  const all = [...new Set(ran.flatMap(({ tests }) => Object.keys(tests)))];
  const titles = all.filter((title) => ran.every((r) => steady(r, title)));
  for (const title of all.filter((title) => !titles.includes(title))) console.log(`left out, not passed every time: ${title}: ${[...new Set(ran.filter((r) => !steady(r, title)).map((r) => r.variant))]}`);
  const per = (variant) => titles.map((title) => middle(ran.filter((r) => r.variant === variant).map((r) => r.tests[title]?.ms ?? NaN)));
  const base = per('playwright');
  for (const variant of variants) {
    const log = join(results, `${variant}.bridge.log`);
    if (!existsSync(log)) continue;
    const by = {};
    for (const line of readFileSync(log, 'utf8').trim().split('\n')) {
      const [op, what, time] = line.split(' ');
      const one = (by[op === 'load' ? `load ${what}` : op] ??= []);
      one.push(Number(time) / 1000);
    }
    console.log(`\n${variant}, questions to the helper in the last run:\n\n| question | times | median ms | together ms |\n|---|---|---|---|`);
    const sum = (list) => list.reduce((a, b) => a + b, 0);
    for (const [what, list] of Object.entries(by).sort(([, a], [, b]) => sum(b) - sum(a)).slice(0, 15)) console.log(`| ${what} | ${list.length} | ${middle(list).toFixed(1)} | ${sum(list).toFixed(0)} |`);
  }
  console.log('\n| test | ' + variants.join(' | ') + ' |\n|---|' + variants.map(() => '---|').join(''));
  titles.forEach((title, at) => console.log(`| ${title.trim()} | ${variants.map((variant) => per(variant)[at].toFixed(0)).join(' | ')} |`));
  console.log(`${name}: ${titles.length} tests, ${rounds} rounds\n`);
  console.log('| tool | test, median ms | against Playwright, median of tests | quarter to quarter over rounds | whole run s | failed | open ms | goto ms |\n|---|---|---|---|---|---|---|---|');
  for (const variant of variants) {
    const mine = per(variant), runs = ran.filter((r) => r.variant === variant);
    const sums = runs.map((r) => middle(titles.map((title) => r.tests[title].ms))).sort((a, b) => a - b);
    const failed = runs.reduce((sum, r) => sum + Object.values(r.tests).filter((t) => !t.ok).length, 0);
    console.log(`| ${variant} | ${middle(mine).toFixed(0)} | ${middle(mine.map((ms, at) => ms - base[at])).toFixed(0)} | ${sums[Math.floor(sums.length / 4)].toFixed(0)} to ${sums[Math.floor((sums.length * 3) / 4)].toFixed(0)} | ${(middle(runs.map((r) => r.whole)) / 1000).toFixed(1)} | ${failed} | ${middle(runs.map((r) => r.calls.open ?? NaN)).toFixed(1)} | ${middle(runs.map((r) => r.calls.goto ?? NaN)).toFixed(1)} |`);
  }
}
process.kill(-server.pid);
process.exit(0);
