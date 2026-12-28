// One table of what run.mjs found. usage: node table.mjs <folder with its results>
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const folder = process.argv[2];
const files = readdirSync(folder, { recursive: true }).filter((file) => /(^|\/)[\w-]+\.json$/.test(file));
const all = files.map((file) => JSON.parse(readFileSync(join(folder, file), 'utf8'))).filter((found) => found.repo).sort((a, b) => a.name.localeCompare(b.name));
const middle = (values = []) => values.toSorted((a, b) => a - b)[Math.floor(values.length / 2)];
const cell = (text) => String(text).replace(/[|\n<>`]/g, ' ').slice(0, 300);
const most = (found, tool) => (found.usage ? Math.max(...found.usage[tool].map(({ together }) => together)) : '-');
const row = (cells) => console.log(`| ${cells.join(' | ')} |`);

row(['Project', 'Listed (both)', 'Run', 'Passed (Playwright)', 'Passed (EveryTest)', 'Same', 'Different', 'Flaky by itself', 'Fail in both', 'Planted failures seen', 'Files in Rust', 'Files in Node', 'Tests at the same time', 'Playwright', 'EveryTest', 'Times']);
row(Array(16).fill('---'));
const totals = { tests: 0, same: 0, different: 0, unsteady: 0, rust: 0, node: 0 };
for (const found of all.filter(({ workers }) => !workers)) {
  const { name, counts, list, node, seconds, flipped, problem } = found;
  if (!counts) {
    row([name, list ? `${list.playwright} / ${list.everytest}` : '-', cell(problem ?? 'stopped early'), ...Array(13).fill('-')]);
    continue;
  }
  const inNode = Math.min(list.files, node.files + node.during.length);
  const [theirs, mine] = [middle(seconds.playwright), middle(seconds.everytest)];
  // times mean nothing when they are not for the same results
  const times = counts.different ? ['-', '-', '-'] : [`${theirs.toFixed(1)} s`, `${mine.toFixed(1)} s`, `${(theirs / mine).toFixed(1)}x`];
  for (const key of ['tests', 'same', 'different', 'unsteady']) totals[key] += counts[key];
  totals.rust += list.files - inNode;
  totals.node += inNode;
  row([name, `${list.playwright} / ${list.everytest}`, counts.tests, found.passed?.playwright.join(', ') ?? '-', found.passed?.everytest.join(', ') ?? '-', counts.same, counts.different, counts.unsteady, counts.failed,
    flipped ? `${flipped.seen} of ${flipped.failed}` : '-', list.files - inNode, inNode, `${most(found, 'playwright')} / ${most(found, 'everytest')}`, ...times]);
}
row(['**All**', '', totals.tests, '', '', totals.same, totals.different, totals.unsteady, '', '', totals.rust, totals.node, '', '', '', '']);
console.log(`\nMedians of whole runs, with the start of the project's own server, on ${all[0]?.processors} processors of GitHub.`);

const compared = all.filter(({ workers }) => workers);
if (compared.length) {
  console.log('\n## With more workers\n\nMedians. Memory is the most that all programs together needed, the project\'s server included.\n');
  row(['Project', 'Workers', 'Tool', 'Tests at the same time', 'Same', 'Different', 'Flaky by itself', 'Time', 'Processors busy', 'Memory']);
  row(Array(10).fill('---'));
  for (const { name, workers } of compared) {
    for (const { workers: count, counts, usage } of workers) {
      for (const [tool, title] of [['playwright', 'Playwright'], ['everytest', 'EveryTest']]) {
        const value = (key) => middle(usage[tool].map((round) => round[key]));
        row([name, count, title, value('together'), counts.same, counts.different, counts.unsteady, counts.different ? '-' : `${value('seconds').toFixed(1)} s`, `${value('busy')} %`, `${value('memory')} MB`]);
      }
    }
  }
}

for (const found of all.filter(({ workers }) => !workers)) {
  const missed = found.flipped?.missed ?? [];
  const problems = [...(found.problems ?? []), ...(found.list?.error ? [found.list.error] : []), ...(found.list?.differ ?? []), ...(found.list?.notes ?? [])];
  const left = found.left?.everytest ?? [];
  if (!found.differences?.length && !missed.length && !problems.length && !left.length && !found.node?.files) continue;
  console.log(`\n### ${found.name}\n`);
  for (const { name, playwright, everytest, reasons } of (found.differences ?? []).slice(0, 15)) {
    console.log(`- ${cell(name)}: Playwright ${playwright.join(', ')}; EveryTest ${everytest.join(', ')}. ${cell([...reasons.everytest, ...reasons.playwright].join(' '))}`);
  }
  if (found.differences?.length > 15) console.log(`- and ${found.differences.length - 15} more tests`);
  for (const { name } of missed) console.log(`- a planted failure was not seen: ${cell(name)}`);
  for (const problem of problems.slice(0, 10)) console.log(`- ${cell(problem)}`);
  for (const args of new Set(left)) console.log(`- left running by EveryTest: ${cell(args)}`);
  for (const reason of [...(found.node?.reasons ?? []), ...(found.node?.during ?? [])].slice(0, 10)) console.log(`- Node: ${cell(reason)}`);
}
