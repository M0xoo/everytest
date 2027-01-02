// Compares two builds of EveryTest on this machine, and fails when the second is clearly slower than the first.
// usage: node bench/gate.mjs <everytest before> <everytest after> [--rounds 20] [--suites web,api] [--limit 5]
//
// The two run right after each other, first one ahead and then the other, so that what the machine does meanwhile hits
// both. Each pair gives one ratio. A case fails when even the low end of what its true median may be is over the limit.
// Where a suite has a `rival`, the second build also takes turns with that tool, and may take at most a fixed part of its
// time: many small losses, each under the limit, would add up unseen.
// Put both on the disk in the same way: on Linux a copied program starts about 5 % faster than one unpacked by tar.
import { realpathSync, writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { median } from './board.mjs';
import { prepare } from './prepare.mjs';

const { values: options, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    rounds: { type: 'string', default: '20' },
    suites: { type: 'string', default: 'web,terminal,commands,api,api-long,database' },
    limit: { type: 'string', default: '5' },
    out: { type: 'string' },
  },
});
const builds = positionals.map((path) => realpathSync(path));
const rounds = Number(options.rounds);
const limit = 1 + Number(options.limit) / 100;
const CASES = [{ mode: 'first', atOnce: 4, warm: false }, { mode: 'later', atOnce: 1, warm: true }];

/** Between which values the true median is, in 99 of 100 cases. Always draws the same numbers. */
function between(ratios) {
  let state = 1;
  const random = () => (state = (state * 48271) % 2147483647) / 2147483647;
  const medians = Array.from({ length: 4000 }, () => median(ratios.map(() => ratios[Math.floor(random() * ratios.length)])));
  medians.sort((a, b) => a - b);
  return [medians[19], medians[3980]];
}

const found = [];
let hasFailed = false;
for (const name of options.suites.split(',')) {
  const { suite, tools, copies, run, standApart, end } = await prepare(name, (all, { rival }) => {
    const us = all.find((tool) => tool.name === 'EveryTest');
    const other = name.endsWith('-long') && all.find((tool) => tool.name === rival?.name);
    return [...builds.map((binary) => ({ ...us, binary })), ...(other ? [other] : [])];
  });
  const [before, after, rival] = tools;
  const cases = CASES.map((how) => ({ ...how, pair: [before, after] }));
  if (rival) cases.push({ mode: 'first', atOnce: 1, warm: false, pair: [rival, after], most: suite.rival.most });
  for (const { mode, pair, most, ...how } of cases) {
    const seconds = [[], []];
    if (how.atOnce === 1) standApart();
    for (let round = 0; round <= rounds; round++) {
      for (const which of round % 2 ? [0, 1] : [1, 0]) {
        const result = await run(pair[which], { ...how, pause: 300 });
        const wrong = suite.tests.filter((title) => result.verdicts[title] !== true);
        if (wrong.length) {
          hasFailed = true;
          console.log(`${name}, ${mode}, ${which ? 'after' : most ? rival.name : 'before'}: did not pass ${wrong.join(', ')}\n${result.said().slice(-2000)}`);
        }
        if (round) seconds[which].push(result.seconds); // the first round fills caches and starts sessions
      }
    }
    const ratios = seconds[1].map((after, i) => after / seconds[0][i]);
    found.push({ name: copies > 1 ? `${suite.name}, ${copies * suite.tests.length} tests` : suite.name, mode, rival: most && rival.name, most, seconds, ratio: median(ratios), range: between(ratios) });
  }
  end();
}

const percent = (ratio) => `${ratio >= 1 ? '+' : '−'}${(Math.abs(ratio - 1) * 100).toFixed(1)} %`;
console.log(`\n| Suite | Run | Before | After | Difference | Between | Verdict |\n${'|---'.repeat(7)}|`);
for (const { name, mode, seconds, ratio, range } of found.filter(({ most }) => !most)) {
  const verdict = range[0] > limit ? 'SLOWER' : range[1] < 1 / limit ? 'faster' : 'no clear difference';
  hasFailed ||= range[0] > limit;
  console.log(`| ${name} | ${mode} | ${seconds.map((all) => `${(median(all) * 1000).toFixed(0)} ms`).join(' | ')} | ${percent(ratio)} | ${range.map(percent).join(' to ')} | ${verdict} |`);
}
const against = found.filter(({ most }) => most);
const part = (ratio) => `${(ratio * 100).toFixed(1)} %`;
if (against.length) console.log(`\n| Suite | Run | Rival | Rival takes | After | Part of its time | Between | At most | Verdict |\n${'|---'.repeat(9)}|`);
for (const { name, mode, rival, most, seconds, ratio, range } of against) {
  hasFailed ||= range[0] > most;
  console.log(`| ${name} | ${mode} | ${rival} | ${seconds.map((all) => `${(median(all) * 1000).toFixed(0)} ms`).join(' | ')} | ${part(ratio)} | ${range.map(part).join(' to ')} | ${part(most)} | ${range[0] > most ? 'TOO SLOW' : 'ok'} |`);
}
console.log(`\n${rounds} rounds. SLOWER means that it is more than ${options.limit} % slower, with 99 % confidence.`);
if (options.out) writeFileSync(options.out, JSON.stringify(found));
process.exitCode = hasFailed ? 1 : 0;
