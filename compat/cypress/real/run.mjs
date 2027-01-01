// Runs the Cypress tests of a real project with Cypress and with EveryTest: how each test ends, what reached the app's server and its
// pages, how long it takes without what the app itself needs, and whether both notice an app that is wrong.
// usage: node run.mjs <name in projects.mjs> <project> <everytest binary> <output> [rounds]   (its app is served already)
import { spawn } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { basename, join, resolve } from 'node:path';
import { stand } from './between.mjs';
import projects from './projects.mjs';

const [name, project, binary, out, rounds = '1'] = process.argv.slice(2);
const { folders, port, server, page, support, begins, slow, faults, wrongPage } = projects[name];
const output = resolve(out);
mkdirSync(output, { recursive: true });
const between = await stand({ port, server, slow, faults });

const unescaped = (text) => text.replace(/&(lt|gt|quot|apos|amp|#x?[\da-f]+);/gi, (_, name) => ({ lt: '<', gt: '>', quot: '"', apos: "'", amp: '&' })[name] ?? String.fromCodePoint(name[1] === 'x' ? Number.parseInt(name.slice(2), 16) : Number(name.slice(1))));
/** Two tests of a file may have one title. */
const adding = (tests) => (file, title, end) => {
  const key = `${basename(file)} › ${title}`;
  let count = 1;
  while ((count > 1 ? `${key} (${count})` : key) in tests) count++;
  tests[count > 1 ? `${key} (${count})` : key] = end;
};
/** By file and full title: whether it passed, and if not why. */
const ofCypress = (folder) => {
  const tests = {};
  const add = adding(tests);
  for (const file of readdirSync(folder)) {
    const text = readFileSync(join(folder, file), 'utf8');
    const spec = unescaped(/ file="([^"]*)"/.exec(text)?.[1] ?? '');
    for (const [, attributes, , inside = ''] of text.matchAll(/<testcase\b((?:[^>"]|"[^"]*")*?)(\/>|>([\s\S]*?)<\/testcase>)/g)) {
      const title = unescaped(/ name="([^"]*)"/.exec(attributes)[1]);
      add(spec, title, /<skipped/.test(inside) ? ['left out'] : /<(failure|error)\b/.test(inside) ? ['failed', unescaped(/message="([^"]*)"/.exec(inside)?.[1] ?? '')] : ['passed']);
    }
  }
  return tests;
};
const STATES = { expected: 'passed', unexpected: 'failed', flaky: 'passed', skipped: 'left out' };
const ofEveryTest = (path) => {
  const tests = {};
  const add = adding(tests);
  const visit = (suite, file, titles) => {
    for (const { title, tests: [{ status, results }] } of suite.specs ?? []) add(file, [...titles, title].join(' '), [STATES[status], ...(status === 'unexpected' ? [results.at(-1)?.errors?.[0]?.message] : []), ...(status === 'flaky' ? [`in attempt ${results.length}`] : [])]);
    for (const child of suite.suites ?? []) visit(child, file, [...titles, child.title]);
  };
  const { suites, errors } = JSON.parse(readFileSync(path, 'utf8'));
  for (const suite of suites) visit(suite, suite.title, []);
  for (const { message } of errors) console.log(`EveryTest: ${message}`);
  return tests;
};

/** What the pages say of their own work, each by the last it said, and of what they got. */
const pages = new Map();
const events = new Map();
const listener = createServer(async (request, response) => {
  const came = Date.now();
  const chunks = [];
  for await (const chunk of request) chunks.push(chunk);
  const text = Buffer.concat(chunks).toString();
  response.writeHead(204).end();
  const { pathname, searchParams } = new URL(request.url, 'http://localhost');
  if (pathname === '/event') {
    const { id, at, count, what } = JSON.parse(text);
    if (!events.has(id)) events.set(id, { at, all: [] });
    events.get(id).all[count] = what;
    return;
  }
  const from = came - Number(searchParams.get('now'));
  const parts = JSON.parse(text || '[]');
  pages.set(searchParams.get('page'), parts.map(([start, end], index) => [from + start, from + Math.min(end, parts[index + 1]?.[0] ?? Infinity)]));
});
await new Promise((done) => listener.listen(3002, done));
const union = (spans) => {
  let [sum, until] = [0, 0];
  for (const [start, end] of spans.toSorted(([a], [b]) => a - b)) {
    sum += Math.max(0, end - Math.max(start, until));
    until = Math.max(until, end);
  }
  return sum;
};
/** Puts a script into the pages of the app, until the next. */
const index = page && join(project, page);
const whole = page && readFileSync(index, 'utf8');
const inject = (script) => {
  const text = script && `<script>${script}</script>`;
  if (page) writeFileSync(index, whole.replace('<head>', () => `<head>${text}`));
  else between.state.script = text;
};

async function run(tool, name) {
  const report = join(output, name);
  rmSync(report, { recursive: true, force: true });
  mkdirSync(report);
  const cypress = [join(project, 'node_modules/.bin/cypress'), 'run', '--browser', process.env.BROWSER ?? 'chrome', '--config', 'video=false', '--spec', folders.map((folder) => `${folder}**/*`).join(','), '--reporter', 'junit', '--reporter-options', `mochaFile=${join(report, '[hash].xml')},toConsole=false,includePending=true`];
  const everytest = [binary, 'check', ...folders, '--no-session', '--reporter', 'list,json'];
  const [command, ...args] = tool === 'cypress' ? cypress : everytest;
  const env = { ...process.env, NO_COLOR: '1', PLAYWRIGHT_JSON_OUTPUT_FILE: join(output, `${name}.json`), XDG_CACHE_HOME: join(output, 'cache') };
  if (tool === 'cypress') delete env.XDG_CACHE_HOME;
  for (const variable of ['CI', 'GITHUB_ACTIONS']) delete env[variable];
  between.take();
  between.busy();
  between.state.waited = 0;
  pages.clear();
  events.clear();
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
  const app = union([...between.busy(), ...[...pages.values()].flat()]) / 1000;
  const got = [...events.values()].map(({ at, all }) => [at, ...all.map((what) => what.join(' '))]);
  writeFileSync(join(output, `${name}.effect.json`), effect.map((one) => JSON.stringify(one)).join('\n'));
  if (got.length) writeFileSync(join(output, `${name}.events.json`), JSON.stringify(got, null, 1));
  for (const line of text.split('\n').filter((one) => one.includes('(failed)'))) console.log(`${name}: ${line.trim()}`);
  const count = (state) => Object.values(tests).filter(([one]) => one === state).length;
  // The reporter of Cypress leaves out the tries before the last one, but each took a picture.
  const again = tool === 'cypress' ? Math.max(0, (text.match(/\(failed\)\.png/g)?.length ?? 0) - count('failed')) : Object.values(tests).filter(([state, tries]) => state === 'passed' && tries).length;
  console.log(`${name}: ${seconds.toFixed(1)} s, exit code ${code}, ${count('passed')} passed (${again} not at the first try), ${count('failed')} failed, ${count('left out')} left out, ${effect.length} requests that change something`);
  return { seconds, tests, effect, app, got, waited: between.state.waited };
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
/** The requests between two beginnings of a test belong together, in whatever order the files ran. */
const byTest = (effect) => {
  const groups = [];
  for (const one of effect) {
    if (!begins || one[1] === begins || !groups.length) groups.push([]);
    groups.at(-1).push(JSON.stringify(one));
  }
  return groups.map((group) => group.join(' ')).sort();
};
/** What only one of two lists has, each as often as it is there. */
const apart = (one, other) => {
  const rest = [...other];
  const missing = one.filter((each) => !(rest.includes(each) && rest.splice(rest.indexOf(each), 1)));
  for (const [who, each] of [['only in Cypress', missing], ['only in EveryTest', rest]]) for (const text of each.slice(0, 8)) console.log(`  ${who}: ${text.slice(0, 600)}`);
  return `${one.length - missing.length} of ${one.length}`;
};
const isSame = (theirs, mine) => `${apart(byTest(theirs.effect), byTest(mine.effect))} ${begins ? 'groups of requests' : 'requests that change something'}`;
const both = async (what) => ({ cypress: await run('cypress', `cypress-${what}`), everytest: await run('everytest', `everytest-${what}`) });

const all = { cypress: [], everytest: [] };
for (let round = 1; round <= Number(rounds); round++) {
  const order = round % 2 ? ['cypress', 'everytest'] : ['everytest', 'cypress'];
  const now = {};
  for (const tool of order) all[tool].push((now[tool] = await run(tool, `${tool}-${round}`)));
  console.log(`round ${round}: ${compare(now.cypress, now.everytest)} tests end the same, ${isSame(now.cypress, now.everytest)} are the same`);
}
const middle = (values) => values.toSorted((a, b) => a - b)[values.length >> 1];
for (const [tool, runs] of Object.entries(all)) console.log(`${tool}: ${middle(runs.map(({ seconds }) => seconds)).toFixed(1)} s (${runs.map(({ seconds }) => seconds.toFixed(1)).join(', ')})`);

// A test that ends right after an action leaves the page before the app has done all it wants. With a pause at the end of each test
// both tools have to see the same requests, and the pages the same events.
const ownSupport = join(project, support);
const before = readFileSync(ownSupport, 'utf8');
appendFileSync(ownSupport, '\nafterEach(() => { cy.wait(1000); });\n');
inject(readFileSync(join(import.meta.dirname, 'events.js'), 'utf8'));
const paused = await both('paused');
const got = ({ got: each }) => each.map((one) => one.join(' | ')).sort();
console.log(`with a pause behind each test: ${compare(paused.cypress, paused.everytest)} tests end the same, ${isSame(paused.cypress, paused.everytest)} are the same`);
console.log(`with a pause behind each test: ${apart(got(paused.cypress), got(paused.everytest))} pages got the same events`);
writeFileSync(ownSupport, before);

// How long the app works, in runs of their own, as recording takes time too: its server, and its pages from a load or an input to the
// last change. The lower of the two is taken off both.
const recorder = readFileSync(join(import.meta.dirname, '../speed/recorder.js'), 'utf8');
// A test may stop the clock of the page, but not that of its events.
inject(
  [
    ['performance.now.bind(performance)', "() => new Event('time').timeStamp"],
    ['window.setTimeout.bind(window)', '(tell) => { const { port1, port2 } = new MessageChannel(); port1.onmessage = tell; port2.postMessage(0); }'],
    ['`/worked?', '`http://localhost:3002/worked?now=${now()}&'],
  ].reduce((text, [old, now]) => {
    if (text.split(old).length !== 2) throw new Error(`the recorder has not ${old} once`);
    return text.replace(old, () => now);
  }, recorder),
);
const works = { cypress: [], everytest: [] };
for (let round = 1; round <= 3; round++) {
  for (const tool of round % 2 ? ['cypress', 'everytest'] : ['everytest', 'cypress']) {
    works[tool].push((await run(tool, `${tool}-app-${round}`)).app);
    if (!pages.size) throw new Error('no page told of its work');
  }
}
// A server that takes 200 ms more now and then has to be seen as the app's.
between.state.wait = 200;
const slower = await both('slower');
between.state.wait = 0;
inject('');
for (const [tool, { app: took, waited }] of Object.entries(slower)) console.log(`${tool}: with ${(waited * 0.2).toFixed(1)} s more at the server the app works ${took.toFixed(1)} s`);
const app = Math.min(...Object.values(works).map(middle));
for (const [tool, runs] of Object.entries(works)) {
  const total = middle(all[tool].map(({ seconds }) => seconds));
  console.log(`${tool}: the app works ${middle(runs).toFixed(1)} s (${runs.map((one) => one.toFixed(1)).join(', ')}), ${(total - app).toFixed(1)} s of ${total.toFixed(1)} s are its own`);
}

between.state.isWrong = true;
if (wrongPage) inject(wrongPage);
const wrong = await both('wrong');
inject('');
console.log(`with an app that is wrong: ${compare(wrong.cypress, wrong.everytest)} tests end the same`);
between.close();
listener.close();
writeFileSync(join(output, 'result.json'), JSON.stringify({ all, paused, works, slower, wrong }));
