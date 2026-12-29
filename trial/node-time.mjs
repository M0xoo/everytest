// Trial only: how long the project's own code takes in Node, step by step, with both tools.
// usage: node node-time.mjs <work> <everytest> <results> <rounds>
import { spawn, spawnSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
const [work_, everytest_, results_, rounds] = process.argv.slice(2);
const [work, everytest, results] = [work_, everytest_, results_].map((path) => resolve(path));
const recipe = JSON.parse(readFileSync(join(import.meta.dirname, '../compat/real/projects/epic-stack.json'), 'utf8'));
const folder = join(work, 'epic-stack');
mkdirSync(folder, { recursive: true }); mkdirSync(results, { recursive: true });
const env = { ...process.env, NO_COLOR: '1', PATH: `${join(folder, 'node_modules/.bin')}:${process.env.PATH}` };
delete env.CI;
const shell = (command) => {
  const { status, stdout, stderr } = spawnSync('bash', ['-eo', 'pipefail', '-c', command], { cwd: folder, env: { ...env, CI: '1' }, encoding: 'utf8', maxBuffer: 1e9 });
  if (status !== 0) throw new Error(`${command}\n${(stdout + stderr).slice(-3000)}`);
};
console.log(`${/model name\s*: (.*)/.exec(readFileSync('/proc/cpuinfo', 'utf8'))?.[1]}, Node ${process.version}\n`);
shell(`git init -q . && git fetch -q --depth 1 https://github.com/${recipe.repo} ${recipe.commit} && git checkout -q FETCH_HEAD`);
for (const command of recipe.install) shell(command);
shell('playwright install chromium');

// --- what tells the time of each step, the same for both tools ---
const utils = join(folder, 'tests/playwright-utils.ts');
let text = readFileSync(utils, 'utf8');
const mark = (name) => `console.log('[mark] ${name} ' + Date.now())\n`;
const replace = (from, to) => {
  if (text.split(from).length !== 2) throw new Error(`not there once: ${from}`);
  text = text.replace(from, () => to);
};
const login = text.indexOf('\tlogin: async');
if (login < 0) throw new Error('no login');
replace('const userData = createUser()', `${mark('begin')}const userData = createUser()\n${mark('made up')}`);
replace('return await prisma.user.create({', `const hash = await getPasswordHash(password)\n${mark('hash')}return await prisma.user.create({`);
replace('hash: await getPasswordHash(password)', 'hash');
replace('const session = await prisma.session.create({', `${mark('user')}const session = await prisma.session.create({`);
replace('const authSession = await authSessionStorage.getSession()', `${mark('session')}const authSession = await authSessionStorage.getSession()`);
replace('const newConfig = {', `${mark('cookie')}const newConfig = {`);
replace('await page.context().addCookies([newConfig])', `await page.context().addCookies([newConfig])\n${mark('added')}`);
replace('await prisma.user.deleteMany({ where: { id: userId } })', `${mark('end')}await prisma.user.deleteMany({ where: { id: userId } })\n${mark('deleted')}`);
writeFileSync(utils, text);
const STEPS = [['begin', 'made up'], ['made up', 'hash'], ['hash', 'user'], ['user', 'session'], ['session', 'cookie'], ['cookie', 'added'], ['begin', 'added'], ['end', 'deleted']];

// --- the helper's Node, with and without source maps, or with a note of all that is said to it ---
const shim = join(work, 'shim');
mkdirSync(shim, { recursive: true });
writeFileSync(join(shim, 'node'), `#!/bin/bash
args=()
for one in "$@"; do
  if [ -n "$HELPER" ] && [[ "$one" == *helper.mjs ]]; then
    cp "$HELPER" "$(dirname "$one")/helper-$(basename "$HELPER")"
    one="$(dirname "$one")/helper-$(basename "$HELPER")"
    echo used >> "$HELPER.used"
  fi
  args+=("$one")
done
case "$*" in *helper.mjs*) [ -n "$NOTES" ] && exec '${process.execPath}' --import '${join(import.meta.dirname, 'notes.mjs')}' "\${args[@]}" ;; esac
exec '${process.execPath}' "\${args[@]}"
`);
chmodSync(join(shim, 'node'), 0o755);

// --- the helper, with one cause after the other taken away ---
const original = readFileSync(join(import.meta.dirname, '../compat/playwright/helper.mjs'), 'utf8');
const ENVIRONMENT = [
  [`function environmentChanges() {
  const changed = [];
  for (const name of new Set([...Object.keys(environment), ...Object.keys(process.env)])) {
    if (environment[name] !== process.env[name]) changed.push([name, process.env[name] ?? null]);
  }
  if (changed.length) environment = { ...process.env };
  return changed;
}`, `function environmentChanges() {
  const now = { ...process.env };
  const changed = Object.keys(now).filter((name) => environment[name] !== now[name]).map((name) => [name, now[name]]);
  for (const name of Object.keys(environment)) if (!(name in now)) changed.push([name, null]);
  environment = now;
  return changed;
}`],
  ['function applyEnvironment(changed) {', 'function applyEnvironment(changed) {\n  if (!changed.length) return;'],
];
const PROXIES = [['const isMadeUp = (value) => types.isProxy(value) && Reflect.ownKeys(value).length === 0;',
  "const isMadeUp = (value) => types.isProxy(value) && (Reflect.ownKeys(value).length === 0 || Object.keys(value).some((name) => typeof value[name] === 'function'));"]];
const SHARED = [['function changes() {', 'function changes() {\n  return [];']];
const NONE = [['function environmentChanges() {', 'function environmentChanges() {\n  return [];']];
const HELPERS = { environment: ENVIRONMENT, proxies: PROXIES, shared: SHARED, both: [...ENVIRONMENT, ...PROXIES], all: [...ENVIRONMENT, ...NONE, ...PROXIES, ...SHARED] };
for (const [name, changes] of Object.entries(HELPERS)) {
  let text = original;
  for (const [from, to] of changes) {
    if (text.split(from).length !== 2) throw new Error(`not there once: ${from}`);
    text = text.replace(from, () => to);
  }
  writeFileSync(join(work, `${name}.mjs`), text);
}

const server = spawn('bash', ['-c', 'PORT=3000 CI=1 PLAYWRIGHT_TEST_BASE_URL=http://localhost:3000 npm run start:mocks'], { cwd: folder, env, stdio: 'ignore', detached: true });
for (let tries = 0; spawnSync('curl', ['-s', '-o', '/dev/null', 'http://127.0.0.1:3000']).status !== 0; tries++) {
  if (tries > 600) throw new Error('no server');
  await new Promise((resume) => setTimeout(resume, 200));
}
const browsers = join(process.env.HOME, '.cache/ms-playwright');
const LIGHT = readdirSync(browsers, { recursive: true }).map((at) => join(browsers, at)).find((at) => /\/(chrome-headless-shell|headless_shell)$/.test(at));
const ours = { EVERYTEST_CHROMIUM: LIGHT, EVERYTEST_WITHOUT: '', PATH: `${shim}:${env.PATH}` };
const NOTES = join(results, 'notes');
mkdirSync(NOTES, { recursive: true });
const VARIANTS = {
  playwright: {}, everytest: ours,
  ...Object.fromEntries(Object.keys(HELPERS).map((name) => [name, { ...ours, HELPER: join(work, `${name}.mjs`) }])),
  everytest_noted: { ...ours, NOTES },
};
const GREP = 'Users can (create notes|edit notes|delete notes|update their basic info|update their password)|Search from home page';
const ran = [];
for (let round = 0; round <= rounds; round++) {
  const names = Object.keys(VARIANTS);
  for (const variant of names.map((_, at) => names[(at + round) % names.length])) {
    const report = join(results, 'report.json');
    rmSync(report, { force: true });
    const [program, verb, ...more] = variant.startsWith('playwright') ? [join(folder, 'node_modules/.bin/playwright'), 'test'] : [everytest, 'check', '--no-session'];
    const done = spawnSync(program, [verb, ...more, '--retries', '0', '--workers', '1', '--reporter', 'json', '--grep', GREP], {
      cwd: folder, encoding: 'utf8', maxBuffer: 1e9, env: { ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: report, PLAYWRIGHT_JSON_OUTPUT_FILE: report, ...VARIANTS[variant] },
    });
    if (!existsSync(report)) throw new Error(`${variant}: no report\n${(done.stdout + done.stderr).slice(-3000)}`);
    const visit = (suite) => {
      for (const spec of suite.specs ?? []) {
        const [result] = spec.tests[0].results;
        const printed = (result.stdout ?? []).map((one) => one.text ?? '').join('');
        const marks = Object.fromEntries([...printed.matchAll(/\[mark\] (.+) (\d+)/g)].map(([, name, at]) => [name, Number(at)]));
        ran.push({ variant, round, title: spec.title, ok: result.status === 'passed', ms: result.duration, marks });
      }
      (suite.suites ?? []).forEach(visit);
    };
    JSON.parse(readFileSync(report, 'utf8')).suites.forEach(visit);
  }
}
process.kill(-server.pid);
for (const name of Object.keys(HELPERS)) if (!existsSync(join(work, `${name}.mjs.used`))) throw new Error(`the helper ${name} was never used`);
writeFileSync(join(results, 'ran.json'), JSON.stringify(ran));

const middle = (list) => { const s = [...list].sort((a, b) => a - b); return (s[(s.length - 1) >> 1] + s[s.length >> 1]) / 2; };
const mean = (list) => list.reduce((a, b) => a + b, 0) / list.length;
const kept = ran.filter(({ round }) => round > 0); // the first round warms up
const failed = kept.filter(({ ok }) => !ok);
const titles = [...new Set(kept.map(({ title }) => title))].filter((title) => !failed.some((one) => one.title === title));
console.log(`${titles.length} tests, ${rounds} rounds; failed: ${failed.map(({ variant, title }) => `${variant} ${title}`).join('; ') || 'none'}\n`);
if (!titles.length) throw new Error('no test passed every time');
console.log(`| mean ms of a test | ${Object.keys(VARIANTS).join(' | ')} |\n|---|${'---|'.repeat(Object.keys(VARIANTS).length)}`);
for (const [from, to] of STEPS) {
  const cells = Object.keys(VARIANTS).map((variant) => {
    const mine = kept.filter((one) => one.variant === variant && titles.includes(one.title));
    const each = mine.filter(({ marks }) => marks[from] && marks[to]).map(({ marks }) => marks[to] - marks[from]);
    return each.length ? `${mean(each).toFixed(1)} (median ${middle(each)}, ${each.length})` : 'none';
  });
  console.log(`| ${from} to ${to} | ${cells.join(' | ')} |`);
}
console.log(`| whole test | ${Object.keys(VARIANTS).map((variant) => mean(kept.filter((one) => one.variant === variant && titles.includes(one.title)).map(({ ms }) => ms)).toFixed(1)).join(' | ')} |`);

// --- what was said between the test and Node from `begin` to `added` ---
const notes = readdirSync(NOTES).flatMap((file) => readFileSync(join(NOTES, file), 'utf8').trim().split('\n').map((line) => JSON.parse(line))).sort((a, b) => a.at - b.at);
const windows = kept.filter(({ variant, marks }) => variant === 'everytest_noted' && marks.begin && marks.added);
const total = { calls: 0, node: 0, cpu: 0, engine: 0 }, byName = new Map();
for (const { marks } of windows) {
  const inside = notes.filter(({ at }) => at >= marks.begin && at <= marks.added + 1);
  const open = new Map();
  let since = marks.begin, last = inside[0];
  for (const one of inside) {
    if (open.size) (total.node += one.at - since), (total.cpu += one.cpu - last.cpu);
    else total.engine += one.at - since;
    since = one.at; last = one;
    if (one.way === 'in' && one.call !== undefined) open.set(one.call, one);
    if (one.way === 'out' && open.has(one.reply)) {
      const asked = open.get(one.reply);
      open.delete(one.reply);
      const known = byName.get(asked.what) ?? { times: 0, ms: 0, cpu: 0, bytes: 0 };
      byName.set(asked.what, { times: known.times + 1, ms: known.ms + one.at - asked.at, cpu: known.cpu + one.cpu - asked.cpu, bytes: known.bytes + one.bytes });
      total.calls++;
    }
  }
}
const count = windows.length;
console.log(`\n${count} logins noted; for each: ${(total.calls / count).toFixed(1)} calls into Node, ${(total.node / count).toFixed(1)} ms with a call open (${(total.cpu / count).toFixed(1)} ms of it Node computes), ${(total.engine / count).toFixed(1)} ms without\n`);
console.log('| call | times a login | ms a login | of it computed | bytes answered |\n|---|---|---|---|---|');
for (const [what, { times, ms, cpu, bytes }] of [...byName].sort(([, a], [, b]) => b.ms - a.ms).slice(0, 25)) console.log(`| \`${what}\` | ${(times / count).toFixed(1)} | ${(ms / count).toFixed(2)} | ${(cpu / count).toFixed(2)} | ${Math.round(bytes / times)} |`);
