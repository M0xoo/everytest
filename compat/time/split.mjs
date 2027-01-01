// How much of each test's time is the app's, which every tool has to wait for, and how much the tool's own. It reads what
// relay.mjs wrote down and the tools' JSON reports, and treats every tool in the same way.
//
// A navigation, an input, or a script that changes the page begins something. From there to the last change that the app
// then makes is the app's time, for a navigation at least until the page is loaded. Waits that the test asks for itself, as
// waits.mjs marked them, are the test's. What is left is the tool's.
//
// usage: node split.mjs <folder> [known]
// The folder has one folder for each run, `<tool>-<round>`, with `report.json` in it. `known`: test names end with how
// many milliseconds the app takes longer than in the test `plain`, or the test `own` waits itself; says how far off each is.
import { createReadStream, readdirSync, readFileSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

const middle = (list) => {
  const sorted = [...list].sort((a, b) => a - b);
  return (sorted[(sorted.length - 1) >> 1] + sorted[sorted.length >> 1]) / 2;
};

/** The stretches of time in which something of `parts` is, in order and apart from each other. */
function joined(parts) {
  const all = [];
  for (const [from, to] of [...parts].sort(([a], [b]) => a - b)) {
    const last = all.at(-1);
    if (last && from <= last[1]) last[1] = Math.max(last[1], to);
    else if (to > from) all.push([from, to]);
  }
  return all;
}

const without = (parts, others) =>
  joined(others).reduce((left, [from, to]) => left.flatMap(([a, b]) => [[a, Math.min(b, from)], [Math.max(a, to), b]].filter(([x, y]) => y > x)), joined(parts));

const length = (parts) => joined(parts).reduce((sum, [from, to]) => sum + to - from, 0) / 1000;

const INPUT = /^Input\.(dispatch|insert|ime|synthesize)/;
const SCRIPT = /^(Runtime\.(evaluate|callFunctionOn)|DOM\.(focus|setFileInputFiles|scrollIntoViewIfNeeded))$/;
/** A page that is being closed changes too, which nobody waits for. */
const CLOSING = /^(Target\.(closeTarget|disposeBrowserContext)|Page\.close)$/;
const CHANGES = new Set(['ScheduleStyleRecalculation', 'InvalidateLayout']);
/** What only the page itself starts. */
const OF_PAGE = new Set(['TimerFire', 'FireAnimationFrame', 'FireIdleCallback', 'ParseHTML', 'XHRReadyStateChange', 'XHRLoad']);
const HANDLED = new Set(['click', 'mousedown', 'mouseup', 'keydown', 'keypress', 'keyup', 'beforeinput', 'input']);
/** All that is read of what a browser records. */
export const NAMES = new Set([...CHANGES, ...OF_PAGE, 'EventDispatch', 'EvaluateScript', 'loadEventEnd']);

async function* lines(file) {
  for await (const line of createInterface({ input: createReadStream(file), crlfDelay: Infinity })) yield line;
}

/** Everything that was said and that happened in the browsers of a run, by the wall clock in microseconds. */
async function recorded(folder) {
  const commands = [];
  const events = [];
  /** The frame that each inner frame is in. */
  const parents = new Map();
  for (const name of readdirSync(folder).filter((file) => file.endsWith('.said')).map((file) => file.slice(0, -5))) {
    let offset;
    const open = new Map();
    const frames = new Map();
    for await (const line of lines(join(folder, `${name}.said`))) {
      const said = JSON.parse(line);
      if (offset === undefined) {
        offset = said.wall * 1000 - said.at;
      } else if (said.to === 'browser') {
        const command = { at: said.at + offset, end: Infinity, method: said.method, frame: said.frameId ?? frames.get(said.sessionId) };
        open.set(said.id, command);
        commands.push(command);
      } else if (said.parent) {
        parents.set(said.frameId, said.parent);
      } else if (said.joined) {
        // The main frame of a tab has the tab's id.
        frames.set(said.joined, said.target);
      } else if (said.id !== undefined && open.has(said.id)) {
        open.get(said.id).end = said.at + offset;
      }
    }
    for await (const line of lines(join(folder, `${name}.trace`))) {
      const { name: kind, ts, dur = 0, pid, args } = JSON.parse(line);
      if (!NAMES.has(kind)) continue;
      const data = args.data ?? args.beginData ?? args;
      events.push({ kind, at: ts + offset, end: ts + offset + dur, pid: `${name} ${pid}`, frame: data.frame, type: data.type, url: data.url });
    }
  }
  const byTime = (a, b) => a.at - b.at;
  return { commands: commands.sort(byTime), events: events.sort(byTime), parents };
}

function* testsOf(report) {
  function* visit(suite, titles) {
    for (const spec of suite.specs ?? []) {
      for (const test of spec.tests) {
        const [first] = test.results;
        const name = [test.projectName, spec.file, spec.line, ...titles, spec.title].join(' › ');
        const printed = (first?.stdout ?? []).map(({ text }) => text ?? '').join('');
        const waits = [...printed.matchAll(/^\[own wait\] (\d+) (\d+)$/gm)].map(([, from, to]) => [from * 1000, to * 1000]);
        if (first) yield { name, waits, title: spec.title, at: Date.parse(first.startTime) * 1000, total: first.duration, passed: test.results.length === 1 && first.status === 'passed' };
      }
    }
    for (const child of suite.suites ?? []) yield* visit(child, [...titles, child.title]);
  }
  for (const file of report.suites ?? []) yield* visit(file, []);
}

/** How far the clocks of a report and a recording may be apart, in microseconds: a test may seem to end before what it waited for. */
const APART = 20_000;

/** The app's time in a test and that of the test's own waits, in milliseconds. */
function timesOf({ at, total, waits }, { commands, events, parents }) {
  const end = at + total * 1000;
  const inside = (list, until = end) => list.filter((one) => one.at >= at && one.at <= until);
  const said = inside(commands);
  const frames = new Set(said.filter(({ method, frame }) => frame && /^Page\.(navigate|reload)/.test(method)).map(({ frame }) => frame));
  // Frames are told of from the outside in.
  for (const [frame, parent] of parents) if (frames.has(parent)) frames.add(frame);
  const seen = inside(events, end + APART);
  const pids = new Set(seen.filter(({ frame }) => frames.has(frame)).map(({ pid }) => pid));

  const begins = said.filter(({ method, frame }) => frames.has(frame) && (/^Page\.(navigate|reload)/.test(method) || INPUT.test(method)));
  const scripts = said.filter(({ method, frame }) => frames.has(frame) && SCRIPT.test(method));
  const ofPage = seen.filter(({ kind, pid, url }) => pids.has(pid) && (OF_PAGE.has(kind) || (kind === 'EvaluateScript' && url)));
  const closings = inside(commands, end + APART).filter(({ method }) => CLOSING.test(method));
  const parts = [];
  for (const event of seen) {
    const isChange = CHANGES.has(event.kind) || event.kind === 'loadEventEnd';
    const isHandler = event.kind === 'EventDispatch' && HANDLED.has(event.type) && pids.has(event.pid);
    if (!(isChange && frames.has(event.frame)) && !isHandler) continue;
    const isOwn = ofPage.some((one) => one.pid === event.pid && one.at <= event.at && one.end >= event.at);
    const script = !isOwn && isChange && scripts.findLast((one) => one.at <= event.at && one.end >= event.at);
    const begin = begins.findLast((one) => one.at <= event.at);
    const from = script && script.at > (begin?.at ?? 0) ? script : begin;
    if (script && from === script) begins.push(script) && begins.sort((a, b) => a.at - b.at);
    if (from && closings.some((one) => one.at >= from.at && one.at <= event.at)) continue;
    if (from) parts.push([from.at, Math.min(end, event.end)]);
  }
  // While the tool does something to the page, the test does not only wait.
  const busy = said.filter((one) => frames.has(one.frame)).map((one) => [one.at, Number.isFinite(one.end) ? one.end : one.at]);
  const own = without(waits.map(([from, to]) => [Math.max(from, at), Math.min(to, end)]), busy);
  return { app: length(without(parts, own)), own: length(own) };
}

/** By test and tool: the total, the app's time and the test's own waits of every round, in milliseconds. */
export async function split(folder) {
  const tests = new Map();
  const runs = readdirSync(folder, { withFileTypes: true }).filter((entry) => !entry.isFile()).map(({ name }) => name).sort();
  for (const run of runs) {
    const [, tool] = run.match(/^(.*)-\d+$/) ?? [];
    if (!tool) continue;
    const text = readFileSync(join(folder, run, 'report.json'), 'utf8');
    const happened = await recorded(join(folder, run));
    for (const test of testsOf(JSON.parse(text.slice(text.indexOf('{'))))) {
      const known = tests.get(test.name) ?? { title: test.title, rounds: {} };
      tests.set(test.name, known);
      (known.rounds[tool] ??= []).push({ total: test.total, ...timesOf(test, happened), passed: test.passed });
    }
  }
  return tests;
}

/** Tests that passed in every round with every tool. The app takes what it took with the tool that kept it least. */
export function judged(tests) {
  const tools = [...new Set([...tests.values()].flatMap(({ rounds }) => Object.keys(rounds)))].sort((a, b) => (b === 'playwright') - (a === 'playwright'));
  const rows = [];
  const left = [];
  for (const [name, { title, rounds }] of tests) {
    const count = Math.max(...tools.map((tool) => rounds[tool]?.length ?? 0));
    if (!tools.every((tool) => rounds[tool]?.length === count && rounds[tool].every(({ passed }) => passed))) {
      left.push(name);
      continue;
    }
    const each = tools.map((tool) => ({ tool, total: middle(rounds[tool].map(({ total }) => total)), app: middle(rounds[tool].map(({ app }) => app)), own: middle(rounds[tool].map(({ own }) => own)) }));
    const least = (take) => Math.min(...each.map(take));
    rows.push({ name, title, app: least(({ app }) => app), own: least(({ own }) => own), each });
  }
  return { tools, rows, left };
}

if (process.argv[1] && realpathSync(process.argv[1]) === import.meta.filename) {
  const [folder, mode] = process.argv.slice(2);
  const { tools, rows, left } = judged(await split(folder));
  if (!rows.length) throw new Error(`no test in ${folder} passed every time with every tool`);
  const sum = (take) => rows.reduce((all, row) => all + take(row), 0);
  const app = sum((row) => row.app);
  const waits = sum((row) => row.own);
  const own = tools.map((_, at) => sum((row) => row.each[at].total) - app - waits);
  console.log(`${rows.length} tests that passed every time; seconds, the sum of all tests\n`);
  console.log('| tool | total | app | the test\'s own waits | tool | app\'s share | tool against the first | app as seen with this tool |\n|---|---|---|---|---|---|---|---|');
  tools.forEach((tool, at) => {
    const total = own[at] + app + waits;
    const seconds = [total, app, waits, own[at]].map((ms) => (ms / 1000).toFixed(2)).join(' | ');
    console.log(`| ${tool} | ${seconds} | ${((app / total) * 100).toFixed(0)} % | ${(own[at] / own[0]).toFixed(2)} | ${(sum((row) => row.each[at].app) / 1000).toFixed(2)} |`);
  });
  for (const name of left) console.log(`\nleft out, as it did not pass every time: ${name}`);
  if (mode === 'known') {
    const kinds = Map.groupBy(rows, ({ title }) => title.replace(/^\d+ /, ''));
    const of = (kind, at, part) => middle(kinds.get(kind).map((row) => row.each[at][part]));
    console.log(`\n| app | known, ms | ${tools.map((tool) => `found with ${tool} | off by`).join(' | ')} |\n|---|---|${'---|---|'.repeat(tools.length)}`);
    for (const kind of kinds.keys()) {
      const known = Number(kind.split(' ').at(-1));
      const part = kind.startsWith('own') ? 'own' : 'app';
      const found = tools.map((_, at) => of(kind, at, part) - of('plain 0', at, part));
      console.log(`| ${kind.split(' ')[0]} | ${known} | ${found.map((ms) => `${ms.toFixed(1)} | ${(ms - known).toFixed(1)}`).join(' | ')} |`);
    }
  }
}
