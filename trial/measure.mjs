// usage: node measure.mjs <project> <work> <everytest> <results> <rounds> <variants|timeline> <test files...>
import { spawn, spawnSync } from 'node:child_process';
import { chmodSync, renameSync, copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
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
};
const [command, url] = servers[name];
const server = spawn('bash', ['-c', command], { cwd: folder, env, stdio: 'ignore', detached: true });
for (let tries = 0; spawnSync('curl', ['-sk', '-o', '/dev/null', url]).status !== 0; tries++) {
  if (tries > 600) throw new Error('no server');
  await new Promise((resume) => setTimeout(resume, 200));
}
const VARIANTS = {
  playwright: null, everytest: '', idle: 'idle', idle_period: 'idle_period', drawn: 'drawn', warm_up: 'warm_up', fonts: 'fonts', spares: 'spares', observer: 'observer', all: 'idle,drawn,warm_up,fonts,observer',
};
const FLAGS = {};
const STAND_IN = { playwright_without: 'without', everytest_with: 'with', everytest_moved: 'moved', light_with: 'with' };
Object.assign(VARIANTS, { playwright_without: null, everytest_with: '', everytest_moved: '', light: '', light_with: '' });
const LIGHT = existsSync(join(process.env.HOME, '.cache/ms-playwright')) && readdirSync(join(process.env.HOME, '.cache/ms-playwright'), { recursive: true }).map((at) => join(process.env.HOME, '.cache/ms-playwright', at)).find((at) => /\/(chrome-headless-shell|headless_shell)$/.test(at));
console.log(`light browser: ${LIGHT?.split('/').slice(-3).join('/')}\n`);
for (const name of Object.keys(FLAGS)) VARIANTS[name] = '';
const once = (variant, more = {}, only = files, workers = name === 'quill' ? '1' : '2') => {
  const report = join(results, 'report.json');
  rmSync(report, { force: true });
  const off = VARIANTS[variant];
  const [program, verb] = off === null ? [playwright, 'test'] : [everytest, 'check'];
  const used = join(results, 'used.json'), watch = process.env.WATCH && spawn('python3', ['-I', join(import.meta.dirname, 'watch.py'), used], { stdio: 'inherit' });
  if (watch) { rmSync(used, { force: true }); spawnSync('sleep', ['0.3']); }
  const began = performance.now();
  const ran = spawnSync(program, [verb, ...only, '--project', recipe.projects[0], '--retries', '0', '--workers', workers, '--reporter', 'json', ...(process.env.GREP ? ['--grep', process.env.GREP] : []), ...(off === null ? [] : ['--no-session'])], {
    cwd: folder, encoding: 'utf8', maxBuffer: 1e9, env: { ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: report, PLAYWRIGHT_JSON_OUTPUT_FILE: report, EVERYTEST_WITHOUT: off ?? '', STAND_IN: STAND_IN[variant] ?? '', ...(variant.startsWith('light') ? { EVERYTEST_CHROMIUM: LIGHT } : {}), STAND_IN_LOG: join(results, `${off === null ? 'playwright' : 'everytest'}.flags.txt`), EVERYTEST_CHROMIUM_FLAGS: FLAGS[variant] ?? '', ...more },
  });
  const whole = performance.now() - began, tests = {};
  if (watch) {
    watch.kill('SIGTERM');
    for (let tries = 0; !existsSync(used) && tries < 100; tries++) spawnSync('sleep', ['0.05']);
    spawnSync('sleep', ['0.1']);
  }
  const visit = (suite, path) => {
    for (const spec of suite.specs ?? []) {
      const [r] = spec.tests[0].results;
      tests[`${path} ${spec.title}:${spec.line}`] = { ms: r.duration, start: r.startTime, ok: r.status === 'passed', error: r.error?.message };
    }
    for (const child of suite.suites ?? []) visit(child, `${path} ${child.title}`);
  };
  if (!existsSync(report)) throw new Error(`${variant}: no report\n${(ran.stdout + ran.stderr).slice(-3000)}`);
  for (const suite of JSON.parse(readFileSync(report, 'utf8')).suites) visit(suite, '');
  return { variant, whole, tests, used: watch ? JSON.parse(readFileSync(used, 'utf8')) : undefined };
};
const middle = (list) => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)];
for (const at of readdirSync(join(process.env.HOME, '.cache/ms-playwright'), { recursive: true })) {
  const program = join(process.env.HOME, '.cache/ms-playwright', at);
  if (!/\/(chrome-headless-shell|headless_shell|chrome)$/.test(program) || existsSync(`${program}.real`)) continue;
  renameSync(program, `${program}.real`);
  copyFileSync(join(import.meta.dirname, 'stand-in.sh'), program);
  chmodSync(program, 0o755);
  console.error('stand-in for', program);
}
once('playwright', {}, files.length ? files : ['src/Examples/Default/index']); once('everytest', {}, files.length ? files : ['src/Examples/Default/index']); // warm up
if (process.env.TRACE) for (const variant of ['everytest', 'everytest_with']) once(variant, { STAND_IN_TRACE: join(results, `${variant}.strace`) }, files, '1');
if (mode === 'time') {
  // Rounds without the relay first: they show what recording costs.
  const plain = [];
  for (let round = 1; round <= Number(rounds); round++) for (const tool of ['playwright', 'everytest']) plain.push(once(tool, {}, files, '1'));
  shell(`'${process.execPath}' '${join(import.meta.dirname, '../compat/time/relay.mjs')}' install`, folder);
  for (let round = 1; round <= Number(rounds); round++) for (const tool of ['playwright', 'everytest']) {
    const to = join(results, 'time', `${tool}-${round}`);
    mkdirSync(to, { recursive: true });
    once(tool, { TIME_FOLDER: to }, files, '1');
    copyFileSync(join(results, 'report.json'), join(to, 'report.json'));
    const count = (end) => readdirSync(to).filter((file) => file.endsWith(end)).length;
    for (let tries = 0; count('.done') < count('.said') && tries < 150; tries++) await new Promise((resume) => setTimeout(resume, 200));
  }
  const sums = (tool) => middle(plain.filter((r) => r.variant === tool).map((r) => Object.values(r.tests).reduce((all, t) => all + t.ms, 0))) / 1000;
  console.log(`${name} without recording, sum of all tests: playwright ${sums('playwright').toFixed(2)} s, everytest ${sums('everytest').toFixed(2)} s\n`);
  console.log(spawnSync(process.execPath, [join(import.meta.dirname, '../compat/time/split.mjs'), join(results, 'time')], { encoding: 'utf8', maxBuffer: 1e9 }).stdout);
  process.kill(-server.pid);
  process.exit(0);
}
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
  console.log(`${name}: ${titles.length} tests, ${rounds} rounds\n`);
  console.log('| tool | test, median ms | against Playwright, median of tests | quarter to quarter over rounds | whole run s | failed |\n|---|---|---|---|---|---|');
  for (const variant of variants) {
    const mine = per(variant), runs = ran.filter((r) => r.variant === variant);
    const sums = runs.map((r) => middle(titles.map((title) => r.tests[title].ms))).sort((a, b) => a - b);
    const failed = runs.reduce((sum, r) => sum + Object.values(r.tests).filter((t) => !t.ok).length, 0);
    console.log(`| ${variant} | ${middle(mine).toFixed(0)} | ${middle(mine.map((ms, at) => ms - base[at])).toFixed(0)} | ${sums[Math.floor(sums.length / 4)].toFixed(0)} to ${sums[Math.floor((sums.length * 3) / 4)].toFixed(0)} | ${(middle(runs.map((r) => r.whole)) / 1000).toFixed(1)} | ${failed} |`);
  }
}
if (existsSync(join(results, `${name}.rounds.json`))) {
  const ran = JSON.parse(readFileSync(join(results, `${name}.rounds.json`), 'utf8'));
  const titles = Object.keys(ran[0].tests).filter((title) => ran.every((r) => r.tests[title]?.ok));
  console.log('\n| sum of the tests, s | median | lowest | highest |\n|---|---|---|---|');
  for (const variant of mode.split(',')) {
    const sums = ran.filter((r) => r.variant === variant).map((r) => titles.reduce((sum, title) => sum + r.tests[title].ms / 1000, 0)).sort((x, y) => x - y);
    console.log(`| ${variant} | ${middle(sums).toFixed(2)} | ${sums[0].toFixed(2)} | ${sums.at(-1).toFixed(2)} |`);
  }
}
if (process.env.WATCH) {
  const ran = JSON.parse(readFileSync(join(results, `${name}.rounds.json`), 'utf8')), variants = mode.split(',');
  const kinds = [...new Set(ran.flatMap((r) => Object.keys(r.used.sums)))];
  const of = (variant, take) => middle(ran.filter((r) => r.variant === variant).map(take));
  const rows = kinds.map((kind) => [kind, ...variants.map((variant) => of(variant, (r) => r.used.sums[kind] ?? 0))]).filter(([, ...all]) => Math.max(...all) >= 0.05).sort((x, y) => Math.max(...y.slice(1)) - Math.max(...x.slice(1)));
  console.log(`\n| processor time, s, median of a run | ${variants.join(' | ')} |\n|---|${variants.map(() => '---|').join('')}`);
  rows.unshift(['all processes of the run', ...variants.map((variant) => of(variant, (r) => Object.values(r.used.sums).reduce((x, y) => x + y, 0)))], ['the whole machine, app server too', ...variants.map((variant) => of(variant, (r) => r.used.machine))]);
  for (const [kind, ...all] of rows) console.log(`| ${kind} | ${all.map((x) => x.toFixed(2)).join(' | ')} |`);
}
process.kill(-server.pid);
process.exit(0);
