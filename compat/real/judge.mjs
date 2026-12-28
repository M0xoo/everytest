// What two reports of the same suite say, compared test by test.
import { readFileSync, writeFileSync } from 'node:fs';
import { relative, resolve } from 'node:path';

const VERDICTS = { expected: 'passed', unexpected: 'failed', flaky: 'flaky', skipped: 'skipped' };
const plain = (text) => text.replace(/\u001b\[[\d;]*m/g, '');
const lines = (message = '') => plain(message).split('\n').map((line) => line.trim()).filter(Boolean).slice(0, 6).join(' | ').slice(0, 600);

/** The tests of a JSON report by their names. Tests of the same name are told apart by their order. */
export function read(report) {
  const tests = new Map();
  const visit = (suite, titles) => {
    for (const spec of suite.specs ?? []) {
      for (const test of spec.tests) {
        const title = [test.projectName, spec.file, ...titles, spec.title].join(' › ');
        let name = title;
        for (let again = 2; tests.has(name); again++) name = `${title} (${again})`;
        const last = test.results.at(-1);
        const verdict = test.status === 'skipped' && test.results.some(({ status }) => status === 'interrupted') ? 'interrupted' : VERDICTS[test.status];
        const error = last?.error?.message ?? last?.errors?.[0]?.message;
        const duration = test.results.reduce((sum, result) => sum + result.duration, 0);
        tests.set(name, { verdict, error: lines(error), duration, file: spec.file, line: spec.line, project: test.projectName });
      }
    }
    for (const child of suite.suites ?? []) visit(child, [...titles, child.title]);
  };
  for (const file of report.suites ?? []) visit(file, []);
  tests.root = report.config?.rootDir;
  tests.dependencies = (report.config?.projects ?? []).flatMap(({ dependencies = [], teardown }) => [...dependencies, teardown ?? []].flat());
  tests.errors = (report.errors ?? []).map(({ message }) => lines(message));
  return tests;
}

/** What each tool said about every test in all of its rounds. A test that Playwright itself judges in two ways proves nothing. */
export function judge(theirs, mine) {
  const counts = { tests: 0, same: 0, different: 0, unsteady: 0, passed: 0, failed: 0, skipped: 0 };
  const differences = [];
  const unsteady = [];
  const steady = [];
  const alsoFail = [];
  const names = new Set([...theirs, ...mine].flatMap((round) => [...round.tests.keys()]));
  const verdicts = (rounds, name) => rounds.map((round) => round.tests.get(name)?.verdict ?? 'missing');
  const reasons = (rounds, name) => [...new Set(rounds.map((round) => round.tests.get(name)?.error).filter(Boolean))];
  for (const name of names) {
    counts.tests++;
    const [expected, got] = [verdicts(theirs, name), verdicts(mine, name)];
    if (new Set(expected).size > 1) {
      counts.unsteady++;
      unsteady.push({ name, playwright: expected, everytest: got, reasons: reasons(theirs, name) });
    } else if (got.every((verdict) => verdict === expected[0])) {
      counts.same++;
      counts[expected[0]]++;
      if (expected[0] === 'passed') steady.push(theirs[0].tests.get(name));
      if (expected[0] === 'failed') alsoFail.push({ name, playwright: reasons(theirs, name), everytest: reasons(mine, name) });
    } else {
      counts.different++;
      differences.push({ name, playwright: expected, everytest: got, reasons: { playwright: reasons(theirs, name), everytest: reasons(mine, name) } });
    }
  }
  const { root, dependencies = [], errors = [] } = theirs[0]?.tests ?? {};
  return { counts, differences, unsteady, alsoFail, steady, root, dependencies, errors: { playwright: errors, everytest: mine[0]?.tests.errors ?? [] } };
}

/** The tests both find, and which files need Node and why. */
export function listed(theirs, mine, native, folder) {
  const count = (places) => {
    const found = new Map();
    for (const place of places) found.set(place, (found.get(place) ?? 0) + 1);
    return found;
  };
  const expected = count([...theirs.values()].map(({ file, line }) => `${relative(folder, resolve(theirs.root, file))}:${line}`));
  const got = count([...plain(mine).matchAll(/^ {2}([^\n›!]+?:\d+) › /gm)].map(([, place]) => place));
  const differ = [...new Set([...expected.keys(), ...got.keys()])].filter((place) => expected.get(place) !== got.get(place));
  const sum = (found) => [...found.values()].reduce((all, count) => all + count, 0);
  const files = new Set([...expected.keys()].map((place) => place.replace(/:\d+$/, ''))).size;
  const all = /Node runs the tests, as EveryTest cannot read their config/.test(mine);
  const some = Number(mine.match(/Node runs (\d+) of the test files/)?.[1] ?? 0);
  const reasons = native.includes('EveryTest cannot translate') ? native.split('EveryTest cannot translate')[1].trim().split('\n').map((line) => line.trim()) : [];
  return {
    playwright: sum(expected), everytest: sum(got), files,
    differ: differ.slice(0, 50).map((place) => `${place}: ${expected.get(place) ?? 0} and ${got.get(place) ?? 0}`),
    error: sum(got) ? undefined : mine.slice(-3000),
    notes: [...new Set([...mine.matchAll(/^ {2}! .*$/gm)].map(([line]) => line.trim()))],
    node: { files: all ? files : some, config: all, reasons: all || some ? (reasons.length ? reasons : [native.slice(-3000)]) : [] },
  };
}

const OPEN = { '(': ')', '[': ']', '{': '}' };
/** Where the bracket at this place is closed again. */
function closing(text, from) {
  const waiting = [];
  for (let at = from; at < text.length; at++) {
    const character = text[at];
    if (character === "'" || character === '"' || character === '`') {
      for (at++; at < text.length && text[at] !== character; at++) if (text[at] === '\\') at++;
    } else if (OPEN[character]) waiting.push(OPEN[character]);
    else if (character === waiting.at(-1)) {
      waiting.pop();
      if (!waiting.length) return at;
    }
  }
  return -1;
}

/**
 * Repeats the first expectation of some tests the other way around, each in another file, and says which. The first one
 * stays, as one for something that is not there yet would hold at once.
 */
export function flip(tests, dependencies, path, wanted) {
  const planted = [];
  const files = new Set();
  for (const { file, line, project } of tests) {
    if (planted.length === wanted) break;
    if (files.has(file) || dependencies.includes(project)) continue;
    const source = readFileSync(path(file), 'utf8');
    const start = source.split('\n').slice(0, line - 1).join('\n').length;
    const later = tests.filter((test) => test.file === file && test.line > line).map((test) => test.line);
    const end = later.length ? source.split('\n').slice(0, Math.min(...later) - 1).join('\n').length : source.length;
    const at = source.slice(start, end).match(/(?:await )?(?<![\w.$])expect\(/);
    if (!at) continue;
    const begin = start + at.index;
    const close = closing(source, begin + at[0].length - 1);
    if (close < 0 || close > end) continue;
    const rest = source.slice(close + 1);
    const matcher = rest.match(/^\s*\.(not\.)?to[A-Z]\w*(?=\()/);
    if (!matcher) continue;
    const over = closing(source, close + 1 + matcher[0].length);
    if (over < 0 || over > end) continue;
    const matched = source.slice(close + 1, over + 1);
    const turned = matcher[1] ? matched.replace(/^(\s*\.)not\./, '$1') : matched.replace(/^(\s*\.)/, '$1not.');
    const twice = `void (${source.slice(begin, over + 1)}, ${source.slice(begin, close + 1)}${turned})`;
    writeFileSync(path(file), source.slice(0, begin) + twice + source.slice(over + 1));
    files.add(file);
    planted.push({ file, line });
  }
  return planted;
}

/** Whether both see that the tests turned around fail. */
export function failures(planted, theirs, mine) {
  const at = ({ file, line }) => ([, test]) => test.file === file && test.line === line;
  const seen = planted.map((place) => {
    const names = [...theirs.tests].filter(at(place)).map(([name]) => name);
    return names.map((name) => ({ name, playwright: theirs.tests.get(name), everytest: mine.tests.get(name) }));
  }).flat();
  const failing = seen.filter(({ playwright }) => playwright.verdict === 'failed');
  const missed = failing.filter(({ everytest }) => everytest?.verdict !== 'failed');
  const tell = ({ name, playwright, everytest }) => ({ name, playwright: playwright.error, everytest: everytest?.error ?? 'missing' });
  return { planted: planted.length, failed: failing.length, seen: failing.length - missed.length, missed: missed.map(tell), reasons: failing.map(tell), problem: mine.problem };
}
