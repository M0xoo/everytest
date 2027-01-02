// Turns what the other comparisons in this repository wrote into rows of the board.
// usage: node bench/read.mjs maestro|project|cypress|desktop|services <file> --run <number> --machine <name> [--commit <hash>] [--date <day>]
//          [--platform mac] [--suite Notes] [--versions 4.1.0,0.0.1] [--how 'one session for all tests']
//          [--browsers 'chrome 161.0.1.2,chrome 161.0.1.2'] (the rival's, then ours) > rows.json
//          [--rounds 2,3,5] (for a rival that needed second tries in the others) [--tried-again] (it did so with the pauses, too)
//
// maestro: compat/maestro/measure.py; project: compat/real/run.mjs; cypress: compat/cypress/real/run.mjs; desktop: bench/desktop/rounds.py, with the rival's name first;
// services: bench/services/compare.mjs, bench/services/others/compare.mjs
import { readFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { median, range, rowId } from './board.mjs';

const text = { type: 'string' };
const { values: given, positionals: [kind, file] } = parseArgs({
  allowPositionals: true,
  options: { run: text, machine: text, commit: text, date: text, platform: text, suite: text, versions: text, how: text, browsers: text, rounds: text, 'tried-again': { type: 'boolean' } },
});
const found = JSON.parse(readFileSync(file, 'utf8'));
const version = (said) => /\d+(\.\d+)+/.exec(String(said))?.[0];
const [theirBrowser, ourBrowser] = given.browsers?.split(',') ?? [];
const base = { ...(given.browsers && { browser: { tool: theirBrowser, everytest: ourBrowser } }), run: Number(given.run), machine: given.machine, date: given.date ?? new Date().toISOString().slice(0, 10) };

/** How many of these tests got the same verdict in every round of both tools, and the one they should get. */
const same = (names, rounds, verdict, meant) => [names.filter((name) => rounds.every((round) => verdict(round, name) === meant(name))).length, names.length];
const namesOf = (rounds, tests) => [...new Set(rounds.flatMap((round) => Object.keys(tests(round))))];

const readers = {
  *maestro() {
    const counted = found.runs.filter(({ round }) => round > 0);
    for (const [group, runs] of Map.groupBy(counted, ({ group }) => group)) {
      const of = (tool) => runs.filter((run) => run.tool === tool);
      const all = namesOf(runs, ({ flows }) => flows);
      const isMeantToFail = (name) => name.startsWith('fails-');
      // Flows that do not end as they should in both are taken off both times, and the row names them.
      // So is `media`, which passes in both but does not do the same in both yet.
      const names = all.filter((name) => name !== 'media' && runs.every(({ flows }) => flows[name] && flows[name].passed !== isMeantToFail(name)));
      const without = all.filter((name) => !names.includes(name));
      const seconds = (tool) => range(of(tool).map((run) => without.reduce((left, name) => left - (run.flows[name]?.seconds ?? 0), run.seconds)));
      const [suite, alone] = group.split(', a start for');
      yield {
        platform: { ios: 'iphone' }[found.platform] ?? found.platform, suite, tool: 'Maestro', mode: 'first', atOnce: 1,
        how: `${alone ? 'a start for every flow' : 'all flows in one process'}${without.length ? `, without ${without.join(' and ')}, on which the two differ` : ''}`, count: names.length,
        versions: { tool: version(found.versions.Maestro), everytest: version(found.versions.EveryTest) }, commit: given.commit ?? found.commit.slice(0, 7),
        same: same(names, runs, (run, name) => run.flows[name]?.passed, (name) => !isMeantToFail(name)),
        ...(names.some(isMeantToFail) && { planted: same(names.filter(isMeantToFail), runs, (run, name) => run.flows[name]?.passed, () => false) }),
        total: { tool: seconds('Maestro'), everytest: seconds('EveryTest') },
      };
    }
  },
  *project() {
    const { counts, usage, seconds, flipped } = found;
    const together = [...usage.playwright, ...usage.everytest].map((round) => round.together);
    yield {
      platform: 'web', suite: found.name, tool: 'Playwright', mode: 'first', atOnce: Math.max(...together) || null, how: 'as the project sets it', count: counts.tests, isProject: true,
      versions: { tool: version(found.playwright), everytest: version(given.versions) }, commit: given.commit,
      // A test on which Playwright does not agree with itself says nothing about anybody.
      same: [counts.same, counts.same + counts.different], ...(flipped && { planted: [flipped.seen, flipped.failed] }),
      ...(found.browsers && { browser: { tool: found.browsers.playwright, everytest: found.browsers.everytest } }),
      // Where no request changes anything, the same requests say no more than that the same pages were opened.
      effect: found.effect && found.requests?.changing === 0 ? null : (found.effect ?? null),
      total: { tool: range(seconds.playwright), everytest: range(seconds.everytest) },
    };
  },
  *cypress() {
    const { all, paused, works, wrong } = found;
    const tools = ['cypress', 'everytest'];
    const counted = given.rounds?.split(',').map(Number) ?? all.cypress.map((_, index) => index + 1);
    const of = (tool) => counted.map((round) => all[tool][round - 1]);
    const ends = ({ tests }, name) => tests[name]?.[0];
    const names = namesOf(tools.flatMap(of), ({ tests }) => tests);
    const broken = names.filter((name) => ends(wrong.cypress, name) === 'failed');
    // What the tests change at the app's server. A test may end before its last requests are sent, so this is from the run with pauses.
    const [theirs, ours] = tools.map((tool) => paused[tool].effect.map((request) => JSON.stringify(request)).sort());
    const more = [...theirs];
    const isAmongTheirs = ours.every((request) => more.includes(request) && more.splice(more.indexOf(request), 1));
    const [theirVersion, ourVersion] = given.versions.split(',');
    yield {
      platform: 'web', suite: given.suite, tool: 'Cypress', mode: 'first', atOnce: 1, how: given.how ?? 'as the project sets it', count: names.length, isProject: true,
      versions: { tool: theirVersion, everytest: ourVersion }, commit: given.commit,
      same: [names.filter((name) => counted.every((_, index) => ends(of('cypress')[index], name) === ends(of('everytest')[index], name))).length, names.length],
      planted: [broken.filter((name) => ends(wrong.everytest, name) === 'failed').length, broken.length],
      effect: theirs.length ? isAmongTheirs && (!more.length || Boolean(given['tried-again'])) : null,
      app: Number(Math.min(...tools.map((tool) => median(works[tool]))).toFixed(4)),
      total: { tool: range(of('cypress').map(({ seconds }) => seconds)), everytest: range(of('everytest').map(({ seconds }) => seconds)) },
    };
  },
  *desktop() {
    const [tool] = found.map(({ name }) => name).filter((name) => name !== 'EveryTest');
    const names = namesOf(found, ({ verdicts }) => verdicts);
    const isMeantToFail = (name) => name.startsWith('must fail');
    const of = (name) => found.filter((run) => run.name === name).map(({ seconds }) => seconds);
    const [theirs, mine] = given.versions.split(',');
    yield {
      platform: given.platform, suite: given.suite, tool, mode: 'first', atOnce: 1, how: given.how, count: names.length,
      versions: { tool: theirs, everytest: mine }, commit: given.commit,
      same: same(names, found, ({ verdicts }, name) => verdicts[name], (name) => (isMeantToFail(name) ? 'fail' : 'pass')),
      planted: same(names.filter(isMeantToFail), found, ({ verdicts }, name) => verdicts[name], () => 'fail'),
      total: { tool: range(of(tool)), everytest: range(of('EveryTest')) },
    };
  },
  *services() {
    for (const { rival, tests, mode, atOnce, how, versions, commit, seconds, same, effect } of found) {
      yield {
        platform: 'database', suite: given.suite, tool: rival, mode, how, count: tests, versions, commit: commit.slice(0, 7), same, effect,
        atOnce: atOnce.tool === atOnce.everytest ? atOnce.tool : `${atOnce.tool} against ${atOnce.everytest}`,
        total: { tool: range(seconds.tool), everytest: range(seconds.everytest) },
      };
    }
  },
};

const results = [...readers[kind]()].map((row) => ({ effect: null, app: null, ...row, ...base }));
// Two ways to run the same flows are two rows.
for (const row of results) row.id = rowId(row) + (row.how === 'a start for every flow' ? '-each' : '') + (kind === 'services' ? `-${row.count}` : '');
console.log(JSON.stringify({ results }, null, 1));
