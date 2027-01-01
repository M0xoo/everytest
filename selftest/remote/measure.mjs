// Measures what it costs to run on another machine: how long until the first test ended, and until everything did.
// usage: node measure.mjs <everytest binary> <machine> [rounds] [again]   (again: this EveryTest is on the machine already)
import { spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { cpus, loadavg } from 'node:os';
import { join } from 'node:path';

const [everytest, machine, rounds = 10, again] = process.argv.slice(2);
const all = realpathSync(mkdtempSync('/tmp/et-measure-'));

/** Milliseconds until the first test ended, and until the command did. */
async function run(project, on) {
  const began = performance.now();
  const child = spawn(everytest, ['check', ...on], { cwd: project, env: { ...process.env, NO_COLOR: '1' } });
  let first;
  let said = '';
  child.stderr.on('data', text => (said += text));
  child.stdout.on('data', text => {
    said += text;
    if (said.includes('✓')) first ??= performance.now() - began;
  });
  const code = await new Promise(done => child.on('close', done));
  if (code !== 0) throw new Error(`ended with ${code}\n${said}`);
  return [first, performance.now() - began, said];
}

async function project(name) {
  const folder = join(all, name);
  mkdirSync(join(folder, 'tests'), { recursive: true });
  writeFileSync(join(folder, 'everytest.config.ts'), `import { defineConfig } from 'everytest';\nexport default defineConfig({ testDir: 'tests' });\n`);
  for (let file = 1; file <= 20; file++) {
    writeFileSync(join(folder, `tests/${file}.spec.ts`), `import { test, expect } from 'everytest';\ntest('adds ${file}', () => {\n  expect(1 + 1).toBe(2);\n});\n`);
  }
  await new Promise(done => spawn('git', ['init', '-q'], { cwd: folder }).on('close', done));
  return folder;
}

const AFAR = ['--on', machine];
const times = {};
const measure = async (name, folder, on) => (times[name] ??= []).push(await run(folder, on));

const load = [];
// EveryTest itself gets there once, which no other run pays for.
if (!again) await measure('there, with EveryTest copied first', await project('warm'), AFAR);
if (!again && !Object.values(times)[0][0][2].includes('Setting up')) throw new Error(`${machine} has this EveryTest already, so what copying it costs cannot be measured`);
for (let round = 1; round <= rounds; round++) {
  const [here, there] = [await project(`here-${round}`), await project(`there-${round}`)];
  await measure('here, first run', here, []);
  await measure('there, first run', there, AFAR);
  await measure('here, second run', here, []);
  await measure('there, second run', there, AFAR);
  for (const folder of [here, there]) writeFileSync(join(folder, 'tests/1.spec.ts'), `import { test } from 'everytest';\ntest('changed', () => {});\n`);
  await measure('here, one file changed', here, []);
  await measure('there, one file changed', there, AFAR);
  load.push(loadavg()[0]);
}
const median = numbers => numbers.sort((a, b) => a - b)[Math.floor(numbers.length / 2)];
const text = number => `${Math.round(number)} ms`.padStart(9);
console.log(`20 tests that do nothing, ${rounds} rounds, medians; ${cpus().length} processors, load ${median(load).toFixed(1)}`);
console.log(`${''.padEnd(36)}first test       end   (slowest end)`);
for (const [name, runs] of Object.entries(times)) {
  const ends = runs.map(([, end]) => end);
  console.log(`${name.padEnd(36)} ${text(median(runs.map(([first]) => first)))} ${text(median(ends))}   (${text(Math.max(...ends)).trim()})`);
}
rmSync(all, { recursive: true });
