// Trial: main and this branch in turns on one machine. node turns.mjs MINUTES OLD NEW
import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
const [minutes, old, now] = process.argv.slice(2);
const ways = { old: resolve(old), now: resolve(now) };
const suites = {
  whole: ['check', '--reporter=line'],
  forty: ['check', '--reporter=line', '--repeat-each=40', '--workers=4', '--grep', 'double clicks', 'notes.spec.ts'],
};
const got = {};
const end = Date.now() + minutes * 60_000;
for (let round = 0; Date.now() < end; round++) {
  for (const suite of Object.keys(suites)) {
    for (const way of round % 2 ? ['now', 'old'] : ['old', 'now']) {
      const began = performance.now();
      const { stdout, stderr, status } = spawnSync(ways[way], suites[suite], { encoding: 'utf8', timeout: 240_000, env: { ...process.env, NO_COLOR: '1' } });
      const ms = Math.round(performance.now() - began);
      const said = `${stdout}${stderr}`;
      const passed = Number(said.match(/(\d+) passed/)?.[1] ?? 0);
      const lost = /desktop.*(ended|crashed|stopped)|process that uses the app ended/i.test(said);
      (got[`${suite} ${way}`] ??= []).push({ ms, status, passed, lost });
      console.log(`${round} ${suite} ${way}: code ${status}, ${passed} passed, ${ms} ms${lost ? ', LOST the plugin' : ''}`);
      if (status !== 0) console.log(said.slice(-1800));
    }
  }
}
for (const [name, runs] of Object.entries(got)) {
  const green = runs.filter(({ status }) => status === 0).map(({ ms }) => ms).sort((a, b) => a - b);
  console.log(`SUM ${name}: ${runs.length} rounds, ${runs.length - green.length} red, ${runs.filter(({ lost }) => lost).length} lost the plugin, median ${green[green.length >> 1]} ms, ${green[0]} to ${green.at(-1)} ms`);
}
if (!Object.values(got).flat().some(({ passed }) => passed)) process.exit(1);
