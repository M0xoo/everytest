// Runs the tests of examples/electron, and some that must fail, with Playwright and with EveryTest, prints every test they judge
// differently, and then how long both take for those that pass. The app itself writes down what is done to it, and that has to be
// the same for both tools: a test that passes only tells what the tool saw.
// usage: node compare.mjs <everytest binary> [rounds] [everytest with planted mistakes]   (with @playwright/test and electron here)
import { spawnSync } from 'node:child_process';
import { appendFileSync, cpSync, mkdirSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { cpus, loadavg } from 'node:os';

const directory = import.meta.dirname;
const [everytest, rounds = '5', planted] = process.argv.slice(2);
const example = `${directory}/example`;
rmSync(example, { recursive: true, force: true });
for (const name of ['app', 'tasks.spec.ts']) cpSync(`${directory}/../../../examples/electron/${name}`, `${example}/${name}`, { recursive: true });
for (const name of ['main.js', 'preload.js']) appendFileSync(`${example}/app/${name}`, readFileSync(`${directory}/effects/${name}`));
cpSync(`${directory}/effects/page.html`, `${example}/app/effects.html`);

const effects = `${directory}/example/effects`;
const run = (command, args, env) => {
  rmSync(effects, { recursive: true, force: true });
  mkdirSync(effects);
  const began = performance.now();
  const { stdout, stderr } = spawnSync(command, args, {
    cwd: directory,
    encoding: 'utf8',
    maxBuffer: 1 << 28,
    env: { ...process.env, EFFECTS: effects, ...env },
  });
  return { stdout, stderr, seconds: (performance.now() - began) / 1000 };
};
// What was done to each app that the last run started. Of steps towards one end, such as the letters of a text, only the last counts.
const done = () =>
  readdirSync(effects)
    .map((file) => {
      const lines = readFileSync(`${effects}/${file}`, 'utf8').trimEnd().split('\n');
      const subject = (line) => /^(text|place) of [^=]*=/.exec(line)?.[0];
      return lines.filter((line, at) => !subject(line) || subject(line) !== subject(lines[at + 1] ?? '')).join('\n');
    })
    .sort();
// Those of one that the other has not, each as often as it has more of them.
const without = (some, others) => {
  const left = [...others];
  return some.filter((one) => !left.includes(one) || (left.splice(left.indexOf(one), 1), false));
};
const same = (theirs, mine) => {
  const [missing, extra] = [without(theirs, mine), without(mine, theirs)];
  if (!theirs.length) throw new Error('the app wrote nothing down');
  return { is: !missing.length && !extra.length, said: `only with playwright:\n${missing.join('\n--\n')}\nonly with everytest:\n${extra.join('\n--\n')}` };
};
// What a tool would run, as `file:line › title`.
const lists = {
  playwright(files) {
    const { stdout, stderr } = run('node_modules/.bin/playwright', ['test', '--list', '--reporter=json', ...files]);
    if (!stdout.startsWith('{')) throw new Error(stdout + stderr);
    const specsIn = (suite) => [...(suite.specs ?? []), ...(suite.suites ?? []).flatMap(specsIn)];
    return JSON.parse(stdout).suites.flatMap(specsIn).map(({ file, line, title }) => `${file}:${line} › ${title}`).sort();
  },
  everytest(files) {
    const { stdout } = run(everytest, ['check', '--no-session', '--list', ...files]);
    return stdout.split('\n').map((line) => line.trim()).filter((line) => line.includes(' › ')).sort();
  },
};
for (const files of [[], ['tasks.spec.ts']]) {
  const [theirs, mine] = [lists.playwright(files), lists.everytest(files)];
  if (!theirs.length || theirs.join('\n') !== mine.join('\n')) {
    throw new Error(`the lists of tests differ, so nothing is compared\nplaywright:\n${theirs.join('\n')}\neverytest:\n${mine.join('\n')}`);
  }
  console.log(`both list the same ${theirs.length} tests for ${files.join(' ') || 'the whole folder'}`);
}

const tools = {
  playwright(files) {
    const { stdout, stderr, seconds } = run('node_modules/.bin/playwright', ['test', '--reporter=json', ...files]);
    const [verdicts, errors, each] = [new Map(), new Map(), []];
    const visit = (suite) => {
      for (const { title, ok, tests } of suite.specs ?? []) {
        verdicts.set(title, ok ? 'passed' : 'failed');
        each.push([title, tests[0].results[0]?.duration ?? 0]);
        errors.set(title, tests[0].results[0]?.error?.message);
      }
      suite.suites?.forEach(visit);
    };
    if (!stdout.startsWith('{')) throw new Error(stdout + stderr);
    JSON.parse(stdout).suites.forEach(visit);
    return { verdicts, errors, seconds, each, effects: done() };
  },
  everytest(files, binary = everytest, env) {
    const last = `${directory}/.everytest/last-run.json`;
    rmSync(last, { force: true });
    const { stdout, seconds } = run(binary, ['check', '--no-session', ...files], env);
    const { tests } = JSON.parse(readFileSync(last, 'utf8'));
    return { verdicts: new Map(tests.map(({ title, verdict }) => [title.split(' › ').at(-1), verdict])), seconds, stdout, each: [...stdout.matchAll(/✓ .* › (.*) ([\d.]+)(ms|s)$/gm)].map(([, name, time, unit]) => [name, time * (unit === 's' ? 1000 : 1)]), effects: done() };
  },
};

const theirs = tools.playwright([]);
const mine = tools.everytest([]);
const names = new Set([...theirs.verdicts.keys(), ...mine.verdicts.keys()]);
const different = [...names].filter((name) => theirs.verdicts.get(name) !== mine.verdicts.get(name));
for (const name of names) console.log(`${name}: playwright ${theirs.verdicts.get(name)}, everytest ${mine.verdicts.get(name)}`);
console.log(`${names.size} tests, ${different.length} judged differently`);
if (different.length) console.log(mine.stdout);
for (const name of different) console.log(`playwright on ${name}: ${theirs.errors.get(name)}`);

const EFFECTS = ['effects.spec.ts'];
const wanted = tools.playwright(EFFECTS).effects;
const again = same(wanted, tools.playwright(EFFECTS).effects);
if (!again.is) throw new Error(`playwright does not do the same twice, so nothing can be compared\n${again.said}`);
const got = same(wanted, tools.everytest(EFFECTS).effects);
console.log(`what ${wanted.length} apps wrote down of clicks, keys, texts, scrolling, menus and drags: ${got.is ? 'the same' : got.said}`);
let isCaught = true;
for (const action of planted ? ['click', 'key', 'text', 'scroll', 'menu', 'drag'] : []) {
  const { effects, verdicts } = tools.everytest(EFFECTS, planted, { PLANTED: action });
  const blind = [...verdicts.values()].filter((verdict) => verdict === 'passed').length;
  const { is } = same(wanted, effects);
  isCaught &&= !is;
  console.log(`${action} does nothing: ${is ? 'NOT ' : ''}caught by what the apps wrote (${blind} of ${verdicts.size} tests pass all the same)`);
}
if (planted) {
  const { is, said } = same(wanted, tools.everytest(EFFECTS, planted).effects);
  isCaught &&= is;
  console.log(`the same build with no mistake chosen: ${is ? 'the same' : said}`);
}

// What starting and ending the app takes without any tool, as often as the tests do it.
const electron = `${directory}/node_modules/electron/dist/${readFileSync(`${directory}/node_modules/electron/path.txt`, 'utf8')}`;
const alone = () => {
  let seconds = 0;
  for (let start = 0; start < 8; start++) {
    seconds += run(electron, [...(process.platform === 'linux' ? ['--no-sandbox'] : []), `${example}/app`], { ALONE: '1' }).seconds;
  }
  return seconds;
};
const times = { playwright: [], everytest: [], 'the app alone': [] };
let passed = !different.length && got.is && isCaught;
let reference;
const parts = {};
for (let round = 0; round < Number(rounds); round++) {
  times['the app alone'].push(alone());
  const order = round % 2 ? ['everytest', 'playwright'] : ['playwright', 'everytest'];
  for (const tool of order) {
    const { verdicts, seconds, effects, each } = tools[tool](['tasks.spec.ts']);
    for (const [name, ms] of each) ((parts[name] ??= {})[tool] ??= []).push(ms);
    reference ??= effects;
    const { is, said } = same(reference, effects);
    const failed = [...verdicts].filter(([, verdict]) => verdict !== 'passed').map(([name]) => name);
    if (failed.length || !verdicts.size) {
      passed = false;
      console.log(`round ${round + 1}, ${tool} failed: ${failed.join(', ') || 'it ran nothing'}`);
    }
    if (!is) {
      passed = false;
      console.log(`round ${round + 1}, ${tool} did something else to the app: ${said}`);
    }
    times[tool].push(seconds);
  }
}
console.log(`${cpus().length} processors, load ${loadavg()[0].toFixed(1)}, one worker, no session kept`);
if (!passed) console.log('NOT PROVEN: these times are of runs that differ');
const median = (seconds) => seconds.toSorted((a, b) => a - b)[seconds.length >> 1];
for (const [tool, seconds] of Object.entries(times)) {
  const own = tool in tools ? `, ${(median(seconds) - median(times['the app alone'])).toFixed(2)} s without the app` : '';
  if (seconds.length) console.log(`${tool}: median ${median(seconds).toFixed(2)} s${own}, of ${seconds.map((s) => s.toFixed(2)).join(', ')}`);
}
process.exitCode = passed ? 0 : 1;
for (const [name, { playwright, everytest: ours }] of Object.entries(parts)) console.log(`EACH ${name}: playwright ${playwright && median(playwright)} ms, everytest ${ours && median(ours)} ms`);
