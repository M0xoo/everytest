// The board: how long EveryTest and its rivals take, on every platform. The numbers are in board.json, which the site reads too.
// usage: node bench/board.mjs                      prints the tables
//        node bench/board.mjs add <results>...     takes over what measure.mjs wrote, and prints them
//        node bench/board.mjs show <results>...    only prints what measure.mjs wrote
import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const FILE = join(import.meta.dirname, 'board.json');
const PLATFORMS = ['web', 'android', 'iphone', 'mac', 'windows', 'linux', 'electron', 'terminal', 'api', 'database'];
/** From how many rounds on each round is compared with its pair. */
const PAIRED = 20;
export const RULE = `With ${PAIRED} rounds or more, each round of EveryTest is compared with the round of the other tool next to it, and one is faster only if the median of these ratios is on its side with 99 % confidence; with fewer, only if neither median is among the rounds of the other.`;
const MODES = { first: 'first run', next: 'later runs', failure: 'after a repair' };

/** The web suites run on Linux, and some on Windows too. */
export const rowId = ({ platform, suite, tool, mode, atOnce, machine }) =>
  [platform, suite, tool, mode, atOnce, ...(platform === 'web' && machine === 'windows' ? [machine] : [])].join(' ').toLowerCase().replaceAll(/[^a-z0-9]+/g, '-');

export function median(values) {
  const sorted = values.toSorted((a, b) => a - b);
  return (sorted[(sorted.length - 1) >> 1] + sorted[sorted.length >> 1]) / 2;
}

export function range(seconds) {
  const [middle, low, high] = [median(seconds), Math.min(...seconds), Math.max(...seconds)].map((value) => Number(value.toFixed(4)));
  return { rounds: seconds.length, median: middle, low, high, ...(seconds.length >= PAIRED && { seconds: seconds.map((value) => Number(value.toFixed(5))) }) };
}

/** Between which values the true median is, in 99 of 100 cases. Always draws the same numbers. */
export function between(ratios) {
  let state = 1;
  const random = () => (state = (state * 48271) % 2147483647) / 2147483647;
  const medians = Array.from({ length: 4000 }, () => median(ratios.map(() => ratios[Math.floor(random() * ratios.length)])));
  medians.sort((a, b) => a - b);
  return [medians[19], medians[3980]];
}

/** Whether EveryTest is 'faster', 'slower' or 'even', by the rule above. */
export function compared({ tool, everytest }) {
  if (Math.min(tool.rounds, everytest.rounds) >= PAIRED) {
    if (tool.seconds?.length !== everytest.seconds?.length || !tool.seconds) throw new Error(`a row of ${PAIRED} rounds or more needs the seconds of each round`);
    const [low, high] = between(everytest.seconds.map((ours, round) => ours / tool.seconds[round]));
    return high < 1 ? 'faster' : low > 1 ? 'slower' : 'even';
  }
  const isAmong = (value, { low, high }) => value >= low && value <= high;
  if (isAmong(tool.median, everytest) || isAmong(everytest.median, tool)) return 'even';
  return everytest.median < tool.median ? 'faster' : 'slower';
}

/**
 * What a row says. It is no speed result unless every test ended the same and did the same to the app, seen from outside
 * both tools. Whether one is faster, RULE says. The bar: faster, and
 * our own time at most half. Being about as fast fails it. It takes five rounds, or three of a whole project.
 */
export function judge({ platform, browser, same, effect, app, own, isProject, total: { tool, everytest } }) {
  if (same[0] !== same[1]) return { word: 'results differ, does not count', isSpeed: false, bar: 'none' };
  if (effect === false) return { word: 'effects differ, does not count', isSpeed: false, bar: 'none' };
  // The browser is part of the time, so on the web both have to start the same one.
  const isBrowserKnown = platform !== 'web' || Boolean(browser?.tool && browser.everytest);
  if (platform === 'web' && isBrowserKnown && browser.tool !== browser.everytest) return { word: 'browsers differ, does not count', isSpeed: false, bar: 'none' };
  const result = compared({ tool, everytest });
  const isFaster = result === 'faster';
  const word = result === 'even' ? 'ABOUT THE SAME' : !isFaster ? 'LOSS' : effect && isBrowserKnown ? 'faster' : 'no win yet';
  const open = [...(effect ? [] : ['effect not checked']), ...(isBrowserKnown ? [] : ['browser not checked']), ...(Math.min(tool.rounds, everytest.rounds) < (isProject ? 3 : 5) ? ['too few rounds'] : [])];
  // The time of the app, and of the waits that the tests themselves have, is that of neither tool.
  const others = (app ?? 0) + (own ?? 0);
  const isHalf = everytest.median - others <= (tool.median - others) / 2;
  // Without the app's time our own may be half of theirs even if the total is not.
  const bar = !isFaster || (!isHalf && app !== null) ? 'FAILED' : open.length ? 'open' : isHalf ? 'met' : 'open, app time not measured';
  return { word: [word, ...open].join(', '), isSpeed: true, bar };
}

const seconds = (value) => (value < 1 ? `${(value * 1000).toFixed(value < 0.1 ? 1 : 0)} ms` : `${value.toFixed(value < 10 ? 2 : 1)} s`);
const total = ({ median, low, high, rounds }) => `${seconds(median)}${low === undefined ? '' : ` (${seconds(low)} to ${seconds(high)})`}, ${rounds}×`;

/** Whole projects and long suites say how fast tests run. The short ones say what a start and one small change take. */
const isLong = ({ isProject, suite }) => Boolean(isProject || suite.endsWith(', long'));

/** What the same tests take when they share one browser context. It is no result when one of them needs a clean browser. */
function sharedIn(row) {
  if (row.platform !== 'web') return '–';
  if (!row.shared) return 'not measured';
  const { everytest, differ, orders, ...shared } = row.shared;
  if (differ.length && row.same[0] === row.same[1]) return `does not count, need a clean browser: ${differ.join(', ')}`;
  const { word, isSpeed } = judge({ ...row, ...shared, total: { ...row.total, everytest } });
  return isSpeed ? `${total(everytest)}, ${word}${orders === undefined ? ', not tried in another order' : ''}` : word;
}

function browserIn({ platform, browser }) {
  if (platform !== 'web') return '–';
  if (!browser?.tool || !browser.everytest) return 'not checked';
  return browser.tool === browser.everytest ? browser.tool : `${browser.tool} against ${browser.everytest}`;
}
export function table(rows, machines) {
  const lines = [];
  const known = rows.toSorted((a, b) => PLATFORMS.indexOf(a.platform) - PLATFORMS.indexOf(b.platform) || isLong(b) - isLong(a));
  for (const [platform, all] of Map.groupBy(known, (row) => row.platform)) {
    lines.push(`\n### ${platform}\n`, '| Suite | Run | At once | Rival | Rival takes | EveryTest takes | EveryTest, shared browser | App | Waits in the tests | Browser | Same results | Effect | Broken test seen | Result | Bar | Measured |', `|${'---|'.repeat(16)}`);
    for (const row of all) {
      const { word, isSpeed, bar } = judge(row);
      const times = row.total.tool.median / row.total.everytest.median;
      const where = `${machines[row.machine] ?? row.machine}, ${row.commit}${row.run ? `, [${row.date}](https://github.com/M0xoo/everytest/actions/runs/${row.run})` : ''}`;
      lines.push(`| ${[
        `${row.suite}, ${row.count}${row.scope ? `, ${row.scope}` : ''}`, MODES[row.mode], row.atOnce ?? 'not known', `${row.tool} ${row.versions.tool}${row.how ? `, ${row.how}` : ''}`,
        ...(isSpeed ? [total(row.total.tool), total(row.total.everytest)] : ['–', '–']), sharedIn(row), row.app === null ? 'not measured' : `${seconds(row.app)}${row.appRun ? `, [measured apart](https://github.com/M0xoo/everytest/actions/runs/${row.appRun})` : ''}`, row.own === undefined ? 'not measured' : seconds(row.own), browserIn(row), row.same.join(' of '), { true: 'the same', false: 'different' }[row.effect] ?? 'not checked',
        row.planted ? row.planted.join(' of ') : 'not tried', isSpeed ? `${word}, ${times.toFixed(times < 10 ? 2 : 0)}x` : word, bar, where,
      ].join(' | ')} |`);
    }
  }
  return lines.join('\n');
}

if (process.argv[1] && realpathSync(process.argv[1]) === import.meta.filename) {
  const [command, ...files] = process.argv.slice(2);
  const board = JSON.parse(readFileSync(FILE, 'utf8'));
  const read = files.flatMap((file) => JSON.parse(readFileSync(file, 'utf8')).results);
  if (command === 'add') {
    const rows = new Map([...board.results, ...read].map((row) => [row.id, row]));
    board.results = [...rows.values()];
    // the seconds of all rounds in one line
    const text = JSON.stringify(board, null, 2).replace(/"seconds": \[[^\]]*\]/g, (list) => list.replace(/\s+/g, ' ').replace('[ ', '[').replace(' ]', ']'));
    writeFileSync(FILE, `${text}\n`);
  }
  // `show` prints what was just measured, without the board.
  console.log(RULE);
  console.log(table(command === 'show' ? read : board.results, board.machines));
  if (command !== 'show') {
    console.log('\n### No rival can do it\n');
    for (const [platform, what] of board.noRival) console.log(`- **${platform}**: ${what}`);
  }
}
