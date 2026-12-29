// Runs the Cypress tests of a real project with Cypress and with EveryTest: how each test ends, what reached the app's server, how
// long it takes, and whether both notice a server that is wrong.
// usage: node run.mjs <project> <everytest binary> <output> [rounds]   (its app is served already, its server listens on 3011)
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { stand } from './between.mjs';

const [project, binary, out, rounds = '1'] = process.argv.slice(2);
const output = resolve(out);
mkdirSync(output, { recursive: true });
const FOLDERS = ['cypress/tests/api/', 'cypress/tests/ui/'];
const FAULTS = [
  [(method, url) => method === 'POST' && url.startsWith('/likes/'), 500, '{}'],
  [(method, url) => method === 'POST' && url.startsWith('/comments/'), 200, '{}'],
  [(method, url) => method === 'GET' && url.startsWith('/notifications'), 200, '{"results":[]}'],
  [(method, url, body) => method === 'POST' && url.startsWith('/graphql') && /deleteBankAccount/i.test(body), 200, '{"data":{"deleteBankAccount":true}}'],
];
const between = await stand({ port: 3001, server: 3011, faults: FAULTS });

const unescaped = (text) => text.replace(/&(lt|gt|quot|apos|amp|#x?[\da-f]+);/gi, (_, name) => ({ lt: '<', gt: '>', quot: '"', apos: "'", amp: '&' })[name] ?? String.fromCodePoint(name[1] === 'x' ? Number.parseInt(name.slice(2), 16) : Number(name.slice(1))));
/** By full title: whether it passed, and if not why. */
const ofCypress = (folder) => {
  const tests = {};
  for (const file of readdirSync(folder)) {
    for (const [, attributes, , inside = ''] of readFileSync(join(folder, file), 'utf8').matchAll(/<testcase\b((?:[^>"]|"[^"]*")*?)(\/>|>([\s\S]*?)<\/testcase>)/g)) {
      const name = unescaped(/ name="([^"]*)"/.exec(attributes)[1]);
      tests[name] = /<skipped/.test(inside) ? ['left out'] : /<(failure|error)\b/.test(inside) ? ['failed', unescaped(/message="([^"]*)"/.exec(inside)?.[1] ?? '')] : ['passed'];
    }
  }
  return tests;
};
const STATES = { expected: 'passed', unexpected: 'failed', flaky: 'passed', skipped: 'left out' };
const ofEveryTest = (path) => {
  const tests = {};
  const visit = (suite, titles) => {
    for (const { title, tests: [{ status, results }] } of suite.specs ?? []) tests[[...titles, title].join(' ')] = [STATES[status], ...(status === 'unexpected' ? [results.at(-1)?.errors?.[0]?.message] : []), ...(status === 'flaky' ? [`in attempt ${results.length}`] : [])];
    for (const child of suite.suites ?? []) visit(child, [...titles, child.title]);
  };
  const { suites, errors } = JSON.parse(readFileSync(path, 'utf8'));
  for (const suite of suites) visit(suite, []);
  for (const { message } of errors) console.log(`EveryTest: ${message}`);
  return tests;
};

async function run(tool, name) {
  const report = join(output, name);
  rmSync(report, { recursive: true, force: true });
  mkdirSync(report);
  const cypress = [join(project, 'node_modules/.bin/cypress'), 'run', '--browser', process.env.BROWSER ?? 'chrome', '--spec', FOLDERS.map((folder) => `${folder}**/*`).join(','), '--reporter', 'junit', '--reporter-options', `mochaFile=${join(report, '[hash].xml')}`];
  const everytest = [binary, 'check', ...FOLDERS, '--no-session', '--reporter', 'list,json'];
  const [command, ...args] = tool === 'cypress' ? cypress : everytest;
  const env = { ...process.env, NO_COLOR: '1', PLAYWRIGHT_JSON_OUTPUT_FILE: join(output, `${name}.json`), XDG_CACHE_HOME: join(output, 'cache') };
  if (tool === 'cypress') delete env.XDG_CACHE_HOME;
  for (const variable of ['CI', 'GITHUB_ACTIONS']) delete env[variable];
  between.take();
  const began = performance.now();
  const child = spawn(command, args, { cwd: project, env, stdio: ['ignore', 'pipe', 'pipe'], detached: true });
  let text = '';
  for (const stream of [child.stdout, child.stderr]) stream.setEncoding('utf8').on('data', (more) => (text += more));
  const timer = setTimeout(() => process.kill(-child.pid, 'SIGKILL'), 25 * 60_000);
  const code = await new Promise((done) => child.on('exit', done));
  clearTimeout(timer);
  const seconds = (performance.now() - began) / 1000;
  writeFileSync(join(output, `${name}.txt`), text);
  const path = join(output, `${name}.json`);
  if (tool === 'everytest' && !existsSync(path)) console.log(`${name} wrote no report:\n${text.slice(-6000)}`);
  const tests = tool === 'cypress' ? ofCypress(report) : existsSync(path) ? ofEveryTest(path) : {};
  const effect = between.take();
  writeFileSync(join(output, `${name}.effect.json`), effect.map((one) => JSON.stringify(one)).join('\n'));
  for (const line of text.split('\n').filter((one) => /is tried again|\(failed\)/.test(one))) console.log(`${name}: ${line.trim()}`);
  const count = (state) => Object.values(tests).filter(([one]) => one === state).length;
  console.log(`${name}: ${seconds.toFixed(1)} s, exit code ${code}, ${count('passed')} passed, ${count('failed')} failed, ${count('left out')} left out, ${effect.length} requests that change something`);
  return { seconds, tests, effect };
}

/** Every test that ends differently. Answers how many end the same. */
const compare = (theirs, mine) => {
  let same = 0;
  for (const name of new Set([...Object.keys(theirs.tests), ...Object.keys(mine.tests)])) {
    const [one, other] = [theirs.tests[name], mine.tests[name]];
    if (one?.[0] === other?.[0]) same++;
    else console.log(`  ${name}\n    cypress: ${one?.join(': ').slice(0, 500) ?? 'no such test'}\n    everytest: ${other?.join(': ').slice(0, 500) ?? 'no such test'}`);
  }
  return `${same} of ${Object.keys(theirs.tests).length}`;
};
/** Seeding begins a test, so the requests between two of them belong together, in whatever order the files ran. */
const byTest = (effect) => {
  const groups = [];
  for (const one of effect) {
    if (one[1] === '/testData/seed' || !groups.length) groups.push([]);
    groups.at(-1).push(JSON.stringify(one));
  }
  return groups.map((group) => group.join(' ')).sort();
};
const isSame = (theirs, mine) => {
  const [one, other] = [byTest(theirs.effect), byTest(mine.effect)];
  const rest = [...other];
  const missing = one.filter((group) => !(rest.includes(group) && rest.splice(rest.indexOf(group), 1)));
  for (const [who, groups] of [['only in Cypress', missing], ['only in EveryTest', rest]]) for (const group of groups.slice(0, 8)) console.log(`  ${who}: ${group.slice(0, 600)}`);
  return `${one.length - missing.length} of ${one.length} groups of requests`;
};

const all = { cypress: [], everytest: [] };
for (let round = 1; round <= Number(rounds); round++) {
  const order = round % 2 ? ['cypress', 'everytest'] : ['everytest', 'cypress'];
  const now = {};
  for (const tool of order) all[tool].push((now[tool] = await run(tool, `${tool}-${round}`)));
  console.log(`round ${round}: ${compare(now.cypress, now.everytest)} tests end the same, ${isSame(now.cypress, now.everytest)} are the same`);
}
between.state.isWrong = true;
const wrong = { cypress: await run('cypress', 'cypress-wrong'), everytest: await run('everytest', 'everytest-wrong') };
console.log(`with a server that is wrong: ${compare(wrong.cypress, wrong.everytest)} tests end the same`);
between.close();
const middle = (values) => values.toSorted((a, b) => a - b)[values.length >> 1];
for (const [tool, runs] of Object.entries(all)) console.log(`${tool}: ${middle(runs.map(({ seconds }) => seconds)).toFixed(1)} s (${runs.map(({ seconds }) => seconds.toFixed(1)).join(', ')})`);
writeFileSync(join(output, 'result.json'), JSON.stringify({ all, wrong }));
