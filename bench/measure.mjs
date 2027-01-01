// Times the same suite in EveryTest and in its rivals, taking turns, and says whether they came to the same results.
// usage: node bench/measure.mjs <suite>[-long] <everytest> [--rounds 7] [--tools playwright,cypress] [--out results]
//
// A suite is a folder in bench/suites with a suite.mjs; bench/README.md says what is in it.
import { spawnSync } from 'node:child_process';
import { mkdirSync, realpathSync, writeFileSync } from 'node:fs';
import { availableParallelism, loadavg } from 'node:os';
import { join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { range, rowId } from './board.mjs';
import { prepare } from './prepare.mjs';

const { values: options, positionals } = parseArgs({
  allowPositionals: true,
  options: { rounds: { type: 'string', default: '7' }, tools: { type: 'string' }, out: { type: 'string', default: 'results' } },
});
const [name, binary] = positionals;
const rounds = Number(options.rounds);
const wanted = options.tools?.split(',');
const out = resolve(options.out);
const SHARED = 'EveryTest, shared browser';
/** The orders in which tests that share a browser have to end the same too. */
const SEEDS = [1, 2, 3];
mkdirSync(out, { recursive: true });

/** EveryTest once more, with one browser context for all tests of a worker, so that they are not kept apart. */
const inSharedBrowser = (us) => ({
  ...us,
  name: SHARED,
  run(how) {
    const { command, env } = us.run(how);
    return { command: [...command, '--isolate', 'false', ...(how.seed ? [`--shuffle=${how.seed}`] : [])], env };
  },
});

const { suite, copies, tools, run, breakTest, end } = await prepare(name, (all, suite) => {
  const chosen = all.filter((tool) => tool.name === 'EveryTest' || !wanted || wanted.includes(tool.name.toLowerCase()));
  const us = chosen.find((tool) => tool.name === 'EveryTest');
  us.binary = realpathSync(binary);
  return suite.platform === 'web' ? [...chosen, inSharedBrowser(us)] : chosen;
});
const AT_ONCE = suite.atOnce ?? [1, 4];
// A long suite on a phone takes minutes, and hardly any of that is the start that a warm tool saves.
const hasNext = copies === 1 || !suite.isHeldByOne;

const seen = [];
const told = new Set();
function keep(round, tool, mode, atOnce, result, expected) {
  const wrong = expected.filter((title) => result.verdicts[title] !== true);
  if (wrong.length || result.code !== 0) {
    const key = `${tool.name} ${mode} ${atOnce}`;
    if (!told.has(key)) console.log(`${key}: exit code ${result.code}, not passed: ${wrong.join(', ') || 'none'}\n${result.said().slice(-12_000)}`);
    told.add(key);
  }
  const { seconds, code, verdicts, effect, browsers, app } = result;
  seen.push({ round, tool: tool.name, mode, atOnce, seconds, code, verdicts, effect, browsers, app, load: loadavg()[0] });
}

const turns = (round, all) => all.map((_, i) => all[(i + round) % all.length]);
/** Whether a tool can keep something ready for its next run. */
const isWarm = (tool) => Boolean(tool.binary || tool.hasWarmRuns);
/** How many rounds each tool noticed that a test was broken on purpose. */
const noticed = Object.fromEntries(tools.map((tool) => [tool.name, 0]));

const isCountedIn = (round) => round > 0 && round <= rounds;
// Where the effects can only be seen in runs that do not count, there is one before the others and one after them.
const last = suite.isSeenOnlyInFiles ? rounds + 1 : rounds;
const began = Date.now();
for (let round = 0; round <= last; round++) { // the first one fills caches and does not count
  for (const atOnce of AT_ONCE) {
    const able = tools.filter((tool) => !tool.isSerial || atOnce === AT_ONCE[0]);
    const runs = able.flatMap((tool) => (isWarm(tool) && hasNext ? [[tool, 'first'], [tool, 'next']] : [[tool, 'first']]));
    for (const [tool, mode] of turns(round, runs)) {
      keep(round, tool, mode, atOnce, await run(tool, { atOnce, warm: mode === 'next', isCounted: isCountedIn(round) }), suite.tests);
    }
  }
  if (copies > 1) {
    // One broken test among all of them has to be noticed too.
    for (const tool of round ? [] : tools) {
      const { restore } = breakTest(tool);
      const broken = await run(tool, { atOnce: AT_ONCE.at(-1), warm: isWarm(tool) && hasNext, isCounted: false });
      if (broken.code !== 0 && broken.verdicts[suite.repaired] === false) noticed[tool.name]++;
      restore();
    }
  } else for (const tool of turns(round, tools)) {
    const { repair, restore } = breakTest(tool);
    const broken = await run(tool, { atOnce: 1, warm: isWarm(tool), only: true });
    if (isCountedIn(round) && broken.code !== 0 && broken.verdicts[suite.repaired] === false) noticed[tool.name]++;
    repair();
    keep(round, tool, 'failure', 1, await run(tool, { atOnce: 1, warm: isWarm(tool), only: true, isCounted: isCountedIn(round) }), [suite.repaired]);
    restore();
  }
  console.log(`round ${round} of ${rounds} done after ${((Date.now() - began) / 60_000).toFixed(1)} min, load ${loadavg()[0].toFixed(1)}`);
}
for (const tool of tools.filter(({ name }) => name === SHARED)) {
  for (const atOnce of AT_ONCE) {
    for (const seed of SEEDS) keep(last + 1, tool, 'shuffled', atOnce, await run(tool, { atOnce, seed, isCounted: false }), suite.tests);
  }
}
end();

const commit = spawnSync('git', ['rev-parse', '--short=7', 'HEAD'], { cwd: import.meta.dirname, encoding: 'utf8' }).stdout.trim();
const inAll = (tool, mode, atOnce) => seen.filter((run) => run.tool === tool && run.mode === mode && run.atOnce === atOnce);
const of = (...which) => inAll(...which).filter(({ round }) => isCountedIn(round));

/** Whether both tools did the same to the app in every round that was looked at; null if nobody looked. */
function isSameEffect(theirs, mine, about) {
  const effects = [...theirs, ...mine].filter(({ effect }) => effect);
  if (!effects.length) return null;
  const all = [...Map.groupBy(effects, ({ effect }) => JSON.stringify(effect))];
  if (all.length === 1) return effects[0].effect.length > 0;
  console.log(`\n${about}: the effects differ`);
  for (const [effect, runs] of all) console.log(`- ${runs.map(({ tool, round }) => `${tool} ${round}`).join(', ')}: ${effect.slice(0, 2500)}`);
  return false;
}

/** The browsers that a tool started, by program and version; null if nobody saw them. */
const browserOf = (runs) => [...new Set(runs.flatMap(({ browsers }) => browsers))].sort().join(' and ') || null;

/** The app's time in a run; the shorter one of the two tools, which leaves more to both. */
const appOf = (...both) => (suite.app ? Math.min(...both.map((runs) => range(runs.map(({ app }) => app)).median)) : null);

const results = [];
const us = tools.find((tool) => tool.binary);
for (const tool of tools.filter((tool) => !tool.binary)) {
  for (const [mode, atOnce] of [...AT_ONCE.flatMap((atOnce) => (hasNext ? [['first', atOnce], ['next', atOnce]] : [['first', atOnce]])), ...(copies > 1 ? [] : [['failure', 1]])]) {
    const theirMode = mode === 'next' && !isWarm(tool) ? 'first' : mode;
    const theirAtOnce = tool.isSerial ? AT_ONCE[0] : atOnce;
    const theirs = of(tool.name, theirMode, theirAtOnce);
    const judged = mode === 'failure' ? [suite.repaired] : suite.tests;
    /** What a row says of EveryTest, run as `name`. */
    const against = (name) => {
      const runs = of(name, mode, atOnce);
      const shuffled = mode === 'failure' ? [] : inAll(name, 'shuffled', atOnce);
      const isSame = (title) => [...theirs, ...runs, ...shuffled].every((run) => run.verdicts[title] === true);
      const seen = [inAll(tool.name, theirMode, theirAtOnce), [...inAll(name, mode, atOnce), ...shuffled]];
      return {
        same: [judged.filter(isSame).length * copies, judged.length * copies], effect: isSameEffect(...seen, `${tool.name} and ${name}, ${mode}, ${atOnce} at once`),
        ...(suite.isBrowserSeen && { browser: { tool: browserOf(seen[0]), everytest: browserOf(seen[1]) } }),
        planted: [Math.min(noticed[tool.name], noticed[name]), copies > 1 ? 1 : rounds],
        differ: judged.filter((title) => !isSame(title)),
        everytest: range(runs.map(({ seconds }) => seconds)),
      };
    };
    const { everytest, differ, ...ours } = against(us.name);
    const row = {
      platform: suite.platform, suite: `${suite.name}${copies > 1 ? ', long' : ''}`, tool: tool.name, mode, atOnce, how: tool.how, count: judged.length * copies,
      versions: { tool: tool.version, everytest: us.version }, commit, machine: process.env.MACHINE ?? 'here',
      date: new Date().toISOString().slice(0, 10), run: Number(process.env.GITHUB_RUN_ID) || null,
      ...ours, total: { tool: range(theirs.map(({ seconds }) => seconds)), everytest }, app: appOf(theirs, of('EveryTest', mode, atOnce)),
      ...(suite.platform === 'web' && { shared: { ...against(SHARED), orders: mode === 'failure' ? null : SEEDS.length } }),
    };
    results.push({ id: rowId(row), ...row });
  }
}
writeFileSync(join(out, `${name}.json`), JSON.stringify({ processors: availableParallelism(), results, runs: seen }, null, 1));
