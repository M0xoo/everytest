// Which calls of Playwright's API real suites make, and which of them EveryTest has and tests. It only reads files.
// usage: node api.mjs <types.d.ts of playwright-core> <types/test.d.ts of playwright> <folder with one folder per suite> > API.md
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';

const [core, runner, suites] = process.argv.slice(2);
const compat = resolve(import.meta.dirname, '../playwright');
const NOT_OF_TESTS = /^(Accessibility|Logger|Android\w*|.*(Options|Descriptor|Credentials|Map|Types))$/;

const names = new Map();
function readTypes(file, isWanted) {
  let owner;
  for (const line of readFileSync(file, 'utf8').split('\n')) {
    const start = /^(?:export )?(?:interface|class) (\w+)/.exec(line);
    if (start) owner = isWanted(start[1]) ? start[1] : undefined;
    else if (line.startsWith('}')) owner = undefined;
    const method = owner && /^ {2}(\w+)(?:<[^>]*>)?\s*\(/.exec(line);
    if (method) names.set(method[1], (names.get(method[1]) ?? new Set()).add(owner));
  }
}
readTypes(core, (name) => !NOT_OF_TESTS.test(name));
readTypes(runner, (name) => name.endsWith('Assertions'));

function* files(folder, kind) {
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const path = join(folder, entry.name);
    if (entry.isDirectory() && !['.git', 'node_modules'].includes(entry.name)) yield* files(path, kind);
    else if (entry.isFile() && kind.test(entry.name) && !entry.name.endsWith('.d.ts') && statSync(path).size < 400_000) yield readFileSync(path, 'utf8');
  }
}
const calls = (text) => [...text.matchAll(/\.(\w+)\s*(?:<[^()<>]*>)?\(/g)].map((match) => match[1]).filter((name) => names.has(name));

const rust = [...files(resolve(import.meta.dirname, '../../crates/engine/src/native'), /\.rs$/)].join('\n');
const node = readdirSync(compat).filter((file) => file.endsWith('.mjs')).map((file) => readFileSync(join(compat, file), 'utf8')).join('\n');
const tested = new Set([...files(join(compat, 'conformance'), /\.[jt]s$/)].flatMap(calls));

const uses = new Map();
let count = 0;
for (const suite of readdirSync(suites)) {
  if (suite === 'microsoft__playwright' || !existsSync(join(suites, suite, '.ok'))) continue;
  const texts = [...files(join(suites, suite), /\.[cm]?[jt]sx?$/)].filter((text) => /playwright|\bpage\b|\bPage\b/.test(text));
  if (texts.length <= 3) continue;
  count++;
  for (const name of texts.flatMap(calls)) {
    const use = uses.get(name) ?? { suites: new Set(), calls: 0 };
    use.suites.add(suite);
    use.calls++;
    uses.set(name, use);
  }
}

const rows = [...uses].map(([name, use]) => ({
  name, suites: use.suites.size, calls: use.calls, owners: [...names.get(name)],
  inRust: rust.includes(`"${name}"`), inNode: new RegExp(`\\b${name}\\b`).test(node), isTested: tested.has(name),
})).sort((a, b) => b.suites - a.suites || b.calls - a.calls);
const both = rows.filter(({ inRust, isTested }) => inRust && isTested);
const percent = (part, all) => `${((100 * part) / all).toFixed(1)} %`;
const sum = (list) => list.reduce((total, row) => total + row.calls, 0);

console.log(`# The calls real suites make

Made by \`api.mjs\` from the tests of ${count} public projects with Playwright. A call is found by its name, so one that
something else has too, such as \`filter\` or \`close\`, is counted too often.

- **${both.length} of ${rows.length}** calls (${percent(both.length, rows.length)}) are in Rust and have a conformance test. They are ${percent(sum(both), sum(rows))} of all places.
- ${rows.filter(({ inRust }) => inRust).length} are in Rust, ${rows.filter(({ inNode }) => inNode).length} in Node.

"Yes" for Rust and Node means that the name is there, not that it does all that Playwright does. That is for the tests.

| Call | Of | Suites | Places | Rust | Node | Tested |
|---|---|---|---|---|---|---|`);
const yes = (is) => (is ? 'yes' : '**no**');
for (const row of rows) console.log(`| \`${row.name}\` | ${row.owners.join(', ')} | ${row.suites} | ${row.calls} | ${yes(row.inRust)} | ${yes(row.inNode)} | ${yes(row.isTested)} |`);
