// What two reports of the same suite say, compared test by test.
import { readFileSync, writeFileSync } from 'node:fs';
import { relative, resolve } from 'node:path';
import { plain } from '../playwright/conformance/report.mjs';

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
    // what Playwright passes at times and EveryTest never is more than bad luck
    const isNeverPassed = expected.includes('passed') && !got.includes('passed');
    if (new Set(expected).size > 1 && !isNeverPassed) {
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

/** Whether no test failed in this round that passes in others: such a failure takes time, or saves it. */
export const isClean = ({ unsteady, differences }, round) => [...unsteady, ...differences].every(({ name }) => round.tests.get(name)?.verdict === 'passed');

const partsOf = ({ url }) => url.split('?')[0].split('/');

/**
 * What the servers got during each test: by its name, the requests in their order. One test runs at a time, so what comes
 * before the next one starts is of the last. Parts of a path that not every round has are names made up for one round.
 */
function requestsIn({ tests }, requests, known) {
  const plainPath = (request) => partsOf(request).map((part) => (known.has(part) && !(part.length >= 8 && /\d/.test(part)) ? part : ':own')).join('/');
  const inTurn = [...tests].sort(([, a], [, b]) => a.start - b.start);
  return new Map(inTurn.map(([name, { start, duration }], at) => {
    const end = inTurn[at + 1]?.[1].start ?? start + duration + 1000;
    const inside = requests.filter((request) => request.at >= start && request.at < end && !request.url.startsWith('/favicon.ico'));
    return [name, inside.map((request) => `${request.method} ${plainPath(request)}`)];
  }));
}

/**
 * Whether the servers got the same with both tools. Playwright's two rounds say what is the same every time, and only that
 * is compared: how often each request came in a test, and their order.
 */
export function sameRequests(theirs, mine, requests) {
  const parts = [...theirs, mine].map(({ tests }) => {
    const [from, to] = [Math.min(...[...tests.values()].map(({ start }) => start)), Math.max(...[...tests.values()].map(({ start, duration }) => start + duration))];
    return new Set(requests.filter(({ at }) => at >= from && at <= to).flatMap(partsOf));
  });
  const known = new Set([...parts[0]].filter((part) => parts.every((round) => round.has(part))));
  const [first, second] = theirs.map((round) => requestsIn(round, requests, known));
  const got = requestsIn(mine, requests, known);
  const count = (list, one) => list.filter((other) => other === one).length;
  const result = { tests: 0, compared: 0, changing: 0, differences: [] };
  for (const [name, a] of first) {
    const passed = [...theirs, mine].every(({ tests }) => tests.get(name)?.verdict === 'passed');
    if (!passed) continue;
    const [b, c] = [second.get(name), got.get(name)];
    const steady = new Set(a.filter((one) => count(a, one) === count(b, one)));
    const only = (list) => list.filter((one) => steady.has(one));
    result.tests++;
    result.compared += only(a).length;
    result.changing += only(a).filter((one) => !/^(GET|HEAD|OPTIONS|UPGRADE) /.test(one)).length;
    const wrong = [...steady].filter((one) => count(c, one) !== count(a, one)).map((one) => `${one}: ${count(a, one)} and ${count(c, one)}`);
    const added = [...new Set(c)].filter((one) => !a.includes(one) && !b.includes(one)).map((one) => `${one}: 0 and ${count(c, one)}`);
    const isOrdered = only(a).join('\n') === only(b).join('\n');
    const order = !wrong.length && isOrdered && only(a).join('\n') !== only(c).join('\n') ? ['the same requests in another order'] : [];
    if (wrong.length || added.length || order.length) result.differences.push({ name, requests: [...wrong, ...added, ...order] });
  }
  return result;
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
    const [first, second] = [source.slice(begin, over + 1), `${source.slice(begin, close + 1)}${turned}`];
    // Two plain statements where it is one, as Rust does not run a `void` with a comma in it.
    const isStatement = /(^|[{};]|[)\]\w'"`])\s*\n\s*$/.test(source.slice(0, begin)) && !/(\b(else|do|return)|^\s*(if|for|while)\b.*\))\s*\n\s*$/m.test(source.slice(0, begin).split('\n').slice(-2).join('\n'))
      && /^\s*(;|\n|$)/.test(source.slice(over + 1));
    const twice = isStatement ? `${first}; ${second}` : `void (${first}, ${second})`;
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
  const isTurned = ({ error }) => /\.not\.to[A-Z]/.test(plain(error ?? ''));
  // One that fails at the expectation before it has not seen the one turned around.
  const missed = failing.filter(({ playwright, everytest }) => everytest?.verdict !== 'failed' || isTurned(playwright) !== isTurned(everytest));
  const tell = ({ name, playwright, everytest }) => ({ name, playwright: playwright.error, everytest: everytest?.error ?? 'missing' });
  return { planted: planted.length, failed: failing.length, seen: failing.length - missed.length, missed: missed.map(tell), reasons: failing.map(tell), problem: mine.problem, node: Number(plain(mine.output).match(/Node runs (\d+) of the test files/)?.[1] ?? 0) };
}
