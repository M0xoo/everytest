// Runs this suite with Cypress and with EveryTest, and prints every test that ends or sees something differently.
// usage: node compare.mjs <everytest binary>   (with Cypress installed here)
// PART=tests leaves out the projects with component tests, PART=components all others.
// What is different and has a reason is in known.json: for all versions, or by version, or only sometimes.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, globSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { PROJECTS as COMPONENTS } from './components.mjs';
import { lines } from './options/lines.mjs';
import { serve } from './server.mjs';
import { begin, forget, seenIn } from './witness.mjs';

const directory = import.meta.dirname;
const IS_WINDOWS = process.platform === 'win32';
const [binary] = process.argv.slice(2);
if (!binary) throw new Error('usage: node compare.mjs <everytest binary>');
const output = process.env.OUTPUT ?? tmpdir();
const cache = join(output, 'cache');
const [HAS_TESTS, HAS_COMPONENTS] = ['components', 'tests'].map((other) => process.env.PART !== other);
const PROJECTS = HAS_COMPONENTS ? COMPONENTS : [];
const NOTHING = { tests: new Map(), seen: [], effects: {}, told: [] };
const read = (path) => JSON.parse(readFileSync(path, 'utf8'));

// Cypress says "pending" for a test that is marked, and "skipped" for one that a failed hook left out.
const STATES = { expected: 'passed', unexpected: 'failed', flaky: 'passed', skipped: 'left out', pending: 'left out' };
const atTry = (state, tries) => (tries > 1 ? `${state} at try ${tries}` : state);
/** What is said in the first paragraph, without colours, times and the place in the code. */
const said = (error) =>
  error
    ?.replace(/\u001b\[[\d;]*m/g, '')
    .split(/\n\s+at |\n\n/)[0]
    .replace(/after \d+ms/g, 'after …ms')
    .replace(/(\n\n|\\n\\n)?https:\/\/on\.cypress\.io\/[\w/-]+/g, '')
    .trim() ?? null;

function cypress(tries = 3) {
  const path = join(output, 'cypress.json');
  const { status, stderr } = spawnSync('node', ['run.mjs', path], { cwd: directory, encoding: 'utf8', maxBuffer: 1 << 28 });
  if (!existsSync(path)) throw new Error(`Cypress did not finish (${status}): ${stderr}`);
  const { version, tests, seen, effects } = read(path);
  // Then Cypress left out the rest of the file, so there is nothing to compare with.
  if (tries > 1 && Object.values(tests).some(({ error }) => error?.includes('Renderer process just crashed'))) {
    console.log("Cypress's own browser crashed: Cypress runs again");
    rmSync(path);
    return cypress(tries - 1);
  }
  const ends = Object.entries(tests).map(([name, { state, attempts, error }]) => [name, { state: atTry(STATES[state] ?? state, attempts.length), error: said(error) }]);
  return { version, tests: new Map(ends), seen, effects };
}

const FILES = globSync('cypress/e2e/*.cy.*', { cwd: directory }).sort();
/** Runs all files at once. When that does not come to an end, each file on its own, so that one does not hide the others. */
async function everytest() {
  const all = HAS_TESTS ? await check('everytest', [], 300) : NOTHING;
  const local = HAS_TESTS ? await check('files', [], 90, join(directory, 'files')) : NOTHING;
  if (!local) unfinished.push('the project without a server');
  const others = [local];
  forget();
  for (const [index, words] of HAS_TESTS ? lines(theirs.version).entries() : []) {
    const line = `line ${index + 1}, `;
    const one = await check(`line-${index + 1}`, words, 60);
    if (!one) unfinished.push(`line ${index + 1} of the options`);
    else others.push({ ...named(line, one), told: [] });
  }
  for (const { name, folder, config } of PROJECTS) {
    const one = await check(name, asComponents(config), 90, join(directory, folder));
    if (!one) unfinished.push(`the component tests with ${name}`);
    else others.push(named(`${name}: `, one));
  }
  if (all) return others.reduce(joined, all);
  console.log('EveryTest did not finish: now each file on its own');
  unfinished.push('all files at once');
  const whole = { tests: new Map(), seen: [], effects: {}, told: [] };
  for (const file of FILES) {
    const one = await check(basename(file).split('.')[0], [file], 90);
    if (!one) {
      unfinished.push(file);
      continue;
    }
    for (const [name, end] of one.tests) whole.tests.set(name, end);
    whole.seen.push(...one.seen);
    whole.told.push(...one.told);
    Object.assign(whole.effects, one.effects);
  }
  return others.reduce(joined, whole);
}
const asComponents = (config) => ['--component', '--config-file', config];
const named = (prefix, one) => ({ ...one, tests: new Map([...one.tests].map(([name, end]) => [`${prefix}${name}`, end])), seen: one.seen.map((entry) => ({ ...entry, title: `${prefix}${entry.title}` })) });
const joined = (all, more) => (more ? { ...all, effects: { ...more.effects, ...all.effects }, tests: new Map([...all.tests, ...more.tests]), seen: [...all.seen, ...more.seen], told: [...all.told, ...more.told] } : all);
const unfinished = [];

async function check(name, files, seconds, project = directory) {
  const facts = join(output, `${name}.facts`);
  const report = join(output, `${name}.json`);
  process.env.EFFECTS = join(output, `${name}.effects`);
  begin(process.env.EFFECTS);
  const told = join(project, '.everytest/last-run.json');
  for (const path of [facts, report, told]) rmSync(path, { force: true });
  const close = await serve([4600, 4601]);
  const env = { ...process.env, FACTS: facts, CYPRESS_FROM_SHELL: 'shell', PLAYWRIGHT_JSON_OUTPUT_FILE: report, XDG_CACHE_HOME: cache };
  let text = '';
  const child = spawn(binary, ['check', ...files, '--reporter', 'json'], { cwd: project, env, detached: !IS_WINDOWS });
  for (const stream of [child.stdout, child.stderr]) stream.setEncoding('utf8').on('data', (more) => (text += more));
  let isLate = false;
  let end;
  const timer = setTimeout(() => {
    isLate = true;
    // It still tells what it knows, and then goes with the browsers that it began.
    child.kill('SIGINT');
    end = setTimeout(() => (IS_WINDOWS ? spawnSync('taskkill', ['/pid', String(child.pid), '/T', '/F']) : process.kill(-child.pid, 'SIGKILL')), 10000);
  }, seconds * 1000);
  await new Promise((resolve) => child.on('exit', resolve));
  clearTimeout(timer);
  clearTimeout(end);
  close();
  writeFileSync(join(output, `${name}.txt`), text);
  if (isLate) {
    const last = existsSync(facts) ? readFileSync(facts, 'utf8').trim().split('\n').at(-1) : '';
    console.log(`${name}: no end after ${seconds} s. The last test that ended: ${last ? JSON.parse(last).title : 'none'}`);
    return null;
  }
  if (!existsSync(report)) throw new Error(`EveryTest wrote no report:\n${text}`);
  const { suites, errors } = read(report);
  for (const { message } of errors) console.log(`EveryTest: ${message}`);
  const tests = new Map();
  const visit = (suite, titles) => {
    for (const { title, tests: found } of suite.specs ?? []) {
      const [{ status, results }] = found;
      const error = results.at(-1)?.errors?.[0]?.message;
      tests.set([...titles, title].join(' › '), { state: atTry(STATES[status], results.length), error: said(error) });
    }
    for (const child of suite.suites ?? []) visit(child, [...titles, child.title]);
  };
  for (const suite of suites) visit(suite, [suite.title.split(/[/\\]/).at(-1)]);
  const lines = existsSync(facts) ? readFileSync(facts, 'utf8').trim().split('\n') : [];
  return { tests, seen: lines.filter(Boolean).map((line) => JSON.parse(line)), effects: seenIn(process.env.EFFECTS), told: existsSync(told) ? read(told).tests : [] };
}

/** Makes a command do nothing in the tests that are about it: at all in "once", and from the second time on in "twice". */
function plant() {
  const [core] = globSync('everytest/runtime-*/cypress/runtime/core.js', { cwd: cache }).map((path) => join(cache, path));
  const source = readFileSync(core, 'utf8');
  const runs = 'const start = () => definition.run.apply(';
  if (source.split(runs).length !== 2) throw new Error('the place where commands run is not known any more');
  const planted = `
const turns = new Map();
const isIdle = (name) => {
  const [about, title] = state.test?.titlePath() ?? [];
  if (about !== name) return false;
  turns.set(state.test, (turns.get(state.test) ?? 0) + 1);
  return title === 'once' || turns.get(state.test) > 1;
};
`;
  const asks = 'const ask = definition.run.apply(command, command.args);';
  if (source.split(asks).length !== 2) throw new Error('the place where queries begin is not known any more');
  writeFileSync(core, planted + source.replace(runs, 'const start = () => isIdle(name) ? undefined : definition.run.apply(').replace(asks, 'const ask = isIdle(command.name) ? () => undefined : definition.run.apply(command, command.args);'));
  // A double that is idle exists, but takes nothing's place.
  const doubles = core.replace(/core\.js$/, 'doubles.js');
  let text = readFileSync(doubles, 'utf8');
  for (const kind of ['stub', 'spy']) {
    const makes = `box.${kind}(...given)`;
    if (text.split(makes).length !== 2) throw new Error(`the place where a ${kind} is made is not known any more`);
    text = text.replace(makes, `box.${kind}(...(isIdle('${kind}') ? [] : given))`);
  }
  writeFileSync(doubles, text);
}

const theirs = cypress();
const mine = await everytest();

/** The browser does not open one page: that has to be told of what needed it, and the rest has to run. */
const PAGES = ['cypress/e2e/queries.cy.js', 'cypress/e2e/queue.cy.js'];
const [opens] = globSync('everytest/runtime-*/cypress/browser.mjs', { cwd: cache }).map((path) => join(cache, path));
const opening = readFileSync(opens, 'utf8');
const unopened = [];
for (const [what, turn] of HAS_TESTS ? [['read', 1], ['run', 2]] : []) {
  const count = join(output, `opened-${what}`);
  writeFileSync(count, '');
  const asks = "await this.send('Browser.getVersion')";
  if (opening.split(asks).length !== 2) throw new Error('the place where a page is opened is not known any more');
  writeFileSync(opens, `import { appendFileSync as note, statSync as sizeOf } from 'node:fs';\n${opening.replace(asks, `(note(${JSON.stringify(count)}, '.'), await this.send(sizeOf(${JSON.stringify(count)}).size === ${turn} ? 'Browser.madeUp' : 'Browser.getVersion'))`)}`);
  const said = await check(`unopened-${what}`, PAGES, 90);
  const failed = [...(said?.tests ?? [])].filter(([, { error }]) => error?.includes(`EveryTest could not open a page to ${what} `)).map(([name]) => name);
  const others = [...(said?.tests ?? [])].filter(([name]) => !failed.includes(name));
  const changed = others.filter(([name, { state }]) => state !== mine.tests.get(name)?.state).map(([name]) => name);
  const isRight = what === 'read' ? failed.length === PAGES.length && !others.length : failed.length === 1 && others.length > 1 && !changed.length;
  if (!isRight) unopened.push(`a page that does not open, to ${what} a file: ${failed.length} tests say so, ${others.length} others ended${changed.length && what === 'run' ? `, not as before: ${changed.join(', ')}` : ''}`);
}
writeFileSync(opens, opening);

plant();
const idle = (HAS_TESTS && (await check('planted', ['cypress/e2e/effects.cy.js'], 180))) || { tests: new Map(), seen: [], effects: {} };
for (const { name, folder, config, effects: file } of PROJECTS.filter(({ effects }) => effects)) {
  const one = await check(`planted-${name}`, [...asComponents(config), file], 60, join(directory, folder));
  for (const [test, end] of one?.tests ?? []) idle.tests.set(`${name}: ${test}`, end);
  Object.assign(idle.effects, one?.effects);
}

/** What differs from run to run in Cypress itself, and its links to its own pages, which EveryTest leaves out. */
const settled = (value) =>
  JSON.stringify(value)
    .replace(/after \d+ms/g, 'after …ms')
    .replace(/(\\n\\n)?https:\/\/on\.cypress\.io\/[\w/-]+/g, '')
    .replaceAll(JSON.stringify(directory).slice(1, -1), '')
    .replace(/ at [\w.<> ]+ \(http[^)]*\)/g, ' at …')
    .replace(/(\\"date\\": \\")[^"\\]+/g, '$1…')
    .replace(/"(expiry|duration|timeStamp|startedAt|endedAt)":[\d.]+/g, '"$1":0');
const bySight = (seen) => new Map(seen.map(({ title, attempt = 0, facts }) => [`${title} #${attempt}`, facts.map(settled)]));

const major = theirs.version.split('.')[0];
const listed = Object.fromEntries(Object.entries(read(join(directory, 'known.json'))).map(([name, why]) => [name, typeof why === 'string' ? why : why[major]]).filter(([name, why]) => why && (COMPONENTS.some((one) => name.startsWith(`${one.name}: `)) ? HAS_COMPONENTS : HAS_TESTS)));
const differs = new Map();
const differ = (name, text) => differs.set(name, [...(differs.get(name) ?? []), text]);
const short = (text) => (text === undefined || text === null ? 'nothing' : text.length > 400 ? `${text.slice(0, 400)}…` : text);
/** Both, from shortly before the place where they part. */
const apart = (cypress, everytest) => {
  let at = 0;
  while (cypress && everytest && at < cypress.length && cypress[at] === everytest[at]) at++;
  const from = at > 120 ? at - 60 : 0;
  const cut = (text) => (text && from ? `…${short(text.slice(from))}` : short(text));
  return `cypress:   ${cut(cypress)}\n      everytest: ${cut(everytest)}`;
};

let wordings = 0;
for (const name of new Set([...theirs.tests.keys(), ...mine.tests.keys()])) {
  const [cypress, everytest] = [theirs.tests.get(name), mine.tests.get(name)];
  if (cypress?.state !== everytest?.state) {
    differ(name, `cypress: ${cypress?.state ?? 'no such test'}   everytest: ${everytest?.state ?? 'no such test'}\n      ${short(everytest?.error ?? cypress?.error)}`);
  } else if (cypress.error !== everytest.error) {
    wordings++;
    differ(name, `fails with other words\n      ${apart(cypress.error, everytest.error)}`);
  }
}
const [theirSight, mySight] = [bySight(theirs.seen), bySight(mine.seen)];
const names = new Map([...theirs.tests.keys()].map((name) => [`${/^(line \d+, |[\w-]+: )/.exec(name)?.[0] ?? ''}${name.split(' › ').slice(1).join(' ')}`, name]));
for (const [key, facts] of theirSight) {
  const name = names.get(key.replace(/ #\d+$/, '')) ?? key;
  const others = mySight.get(key);
  if (!others) {
    differ(name, `${key}: EveryTest saw nothing`);
    continue;
  }
  for (let index = 0; index < Math.max(facts.length, others.length); index++) {
    if (facts[index] !== others[index]) differ(name, `sees something else\n      ${apart(facts[index], others[index])}`);
  }
}
for (const key of mySight.keys()) if (!theirSight.has(key)) differ(key, 'only EveryTest got here');


// Whether both ended the same says little about a command that changes something: the application has to have seen the same.
const EFFECTS = /^(?:([\w-]+): )?effects\.cy\.jsx? › (.+) › (.+)$/;
/** The command that a test is about, with its framework. */
const aboutOf = (name) => {
  const [, framework, command, title] = EFFECTS.exec(name) ?? [];
  return command && { command: [framework, command].filter(Boolean).join('-'), title };
};
const proven = new Map();
for (const name of theirs.tests.keys()) {
  if (!aboutOf(name)) continue;
  const { command, title } = aboutOf(name);
  const [cypress, everytest, without] = [theirs, mine, idle].map(({ effects }) => JSON.stringify(effects[`${command}-${title}`]));
  if (cypress === undefined) differ(name, 'the application saw nothing of it in Cypress');
  else if (cypress !== everytest) differ(name, `has another effect\n      ${apart(cypress, everytest)}`);
  else if (!idle.tests.has(name)) differ(name, 'the build with idle commands did not get here');
  else if (cypress === without && idle.tests.get(name).state === 'passed') differ(name, 'a command that does nothing is not noticed');
  const isProven = theirs.tests.get(name).state === 'passed' && !differs.has(name);
  proven.set(command, (proven.get(command) ?? true) && isProven);
}

// What pages with rules of their own and pages of other origins did, as the application saw it.
const WATCHED = { 'security.cy.js': 'security rules', 'origin.cy.js': 'other origins' };
const watched = Object.fromEntries(Object.keys(WATCHED).map((file) => [file, [...theirs.tests.keys()].filter((name) => name.startsWith(`${file} › `))]));
for (const name of Object.values(watched).flat()) {
  const key = name.split(' › ').at(-1).replaceAll(' ', '-').replaceAll(':', '');
  const [cypress, everytest] = [theirs, mine].map(({ effects }) => JSON.stringify(effects[key]));
  if (cypress !== everytest) differ(name, `has another effect\n      ${apart(cypress, everytest)}`);
}

// What EveryTest tells about a test beside how it ended: the steps with their time, the page at the failure, and nothing secret.
const untold = [];
const isStep = (steps, wanted) => steps.some(({ title, steps: inner }) => title.includes(wanted) || isStep(inner, wanted));
let timelines = 0;
for (const { title, steps = [], errors = [], page, duration } of mine.told) {
  const [place, command, ...more] = title.split(' › ');
  if (steps.some(({ start, duration: took }) => !(start >= 0 && took >= 0 && start + took <= duration + 50))) untold.push(`${title}: a step outside the time of its test`);
  // In the Chrome that 13 is compared in, our script is not there in a frame of another origin.
  const isOutOfReach = major === '13' && place.includes('origin.cy.js');
  if (errors.some(({ message }) => message.includes('Expected to find element: `')) && !page && !isOutOfReach) untold.push(`${title}: no page at the failure`);
  // A stub and a spy are no commands of their own.
  if (!place.includes('effects.cy.js') || !more.length || ['stub', 'spy'].includes(command)) continue;
  if (isStep(steps, `.${command}(`)) timelines++;
  else untold.push(`${title}: its command is not among the steps`);
  if (isStep(steps, 'aB{enter}')) untold.push(`${title}: a step shows what was typed`);
}
console.log(`${timelines} tests of a command show it among their steps, ${mine.told.filter(({ page }) => page).length} failed tests show their page`);
if (!timelines) untold.push('no test has steps');
untold.push(...unopened);
for (const text of untold) console.log(text);

let unexpected = 0;
for (const [name, texts] of differs) {
  if (listed[name]) continue;
  unexpected++;
  console.log(`${name}\n    ${texts.join('\n    ')}`);
}
const gone = Object.keys(listed).filter((name) => !differs.has(name) && !listed[name].sometimes);
for (const name of gone) console.log(`${name}: is listed as different, but is the same now`);
const total = theirs.tests.size;
const same = [...theirs.tests.keys()].filter((name) => !differs.has(name)).length;
const judged = [...theirs.tests].filter(([name, { state }]) => mine.tests.get(name)?.state === state).length;
console.log(`Cypress ${theirs.version}: ${total} tests, ${judged} end the same, ${same} also say and see the same (${wordings} fail with other words)`);
const byEffect = [...proven.values()].filter(Boolean).length;
const verdictOnly = [...theirs.tests].filter(([name, { state }]) => !Object.values(watched).flat().includes(name) && !proven.get(aboutOf(name)?.command) && mine.tests.get(name)?.state === state).length;
console.log(`proven by effect: ${byEffect} of ${proven.size} commands that change something`);
for (const [file, names] of Object.entries(watched)) console.log(`${WATCHED[file]}: ${names.filter((name) => !differs.has(name)).length} of ${names.length} tests end the same with the same effect`);
console.log(`same verdict only: ${verdictOnly} tests`);
console.log(`not proven: ${[...proven].filter(([, isProven]) => !isProven).map(([command]) => command).join(', ') || 'none'}`);
writeFileSync(join(output, 'differences.json'), JSON.stringify(Object.fromEntries(differs), null, 1));
if (unfinished.length) console.log(`did not finish: ${unfinished.join(', ')}`);
const reasons = [
  !total && 'Cypress ran no test',
  unexpected && `${unexpected} differences that known.json does not list`,
  gone.length && `${gone.length} listed differences that are gone`,
  untold.length && `${untold.length} things not told as they should be: ${untold.join('; ')}`,
  unfinished.length && 'EveryTest did not finish',
].filter(Boolean);
if (reasons.length) console.log(`FAILED: ${reasons.join('\n        ')}`);
process.exitCode = reasons.length ? 1 : 0;
