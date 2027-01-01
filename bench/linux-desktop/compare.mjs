// The same tests with EveryTest and with dogtail, on X11: node compare.mjs <everytest> <python with dogtail> [rounds]
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';

const [everytest, python, rounds = '11'] = process.argv.slice(2);
const here = import.meta.dirname;
const LETTER = 'Dear Ada, thanks for the chair';
// What the app of each test writes down itself. Whoever has other effects did not do the same.
const EFFECTS = [
  ['Emptied'],
  ['Chose Tool 2', 'Chose Tool 4'],
  ['Made of pine', 'Light on', 'Light off'],
  [...LETTER].map((_, at) => `Letter ${LETTER.slice(0, at + 1)}`),
];
const TESTS = EFFECTS.length;
// One display and one bus for all its tests. It starts neither by itself.
const dogtail = ['xvfb-run', '-a', '-s', '-screen 0 1280x1024x24', 'dbus-run-session', '--', 'sh', '-c', 'openbox & exec "$0" dogtail_tests.py', python];
const tools = [
  { name: 'EveryTest', folder: 'everytest', command: [everytest, 'check', '--no-session'] },
  { name: 'dogtail', folder: '.', command: dogtail },
  { name: 'dogtail, without its pauses', folder: '.', command: dogtail, env: { FAST: '1' } },
];

function run({ folder, command, env }, more = {}) {
  const records = mkdtempSync('/tmp/records-');
  const began = performance.now();
  const { status, stdout, stderr } = spawnSync(command[0], command.slice(1), {
    cwd: join(here, folder), env: { ...process.env, NO_COLOR: '1', RECORDS: records, ...env, ...more }, encoding: 'utf8',
  });
  const time = performance.now() - began;
  // Each tool's own count.
  const said = stdout + stderr;
  const count = (pattern) => Number(said.match(pattern)?.[1] ?? 0);
  const passed = count(/(\d+) passed/) || count(/^Ran (\d+) tests/m) - count(/failures=(\d+)/) - count(/errors=(\d+)/);
  const effects = readdirSync(records).map((name) => readFileSync(join(records, name), 'utf8').trim().split('\n'));
  rmSync(records, { recursive: true });
  const isSame = JSON.stringify(effects.sort()) === JSON.stringify(EFFECTS.toSorted());
  return { time, passed, holds: status === 0 && passed === TESTS && isSame, said: `${said}\n${JSON.stringify(effects)}` };
}

const times = new Map(tools.map((tool) => [tool, []]));
const failures = new Map(tools.map((tool) => [tool, 0]));
for (const tool of tools) {
  const { holds, said } = run(tool);
  if (!holds) console.log(`${tool.name}, warming up:\n${said}`);
}
for (const tool of tools) {
  const { passed, said } = run(tool, { IGNORES: '1' });
  if (passed) throw new Error(`${tool.name} passes ${passed} tests with an app that does nothing:\n${said}`);
}
for (let round = 0; round < Number(rounds); round++) {
  for (const tool of round % 2 ? tools.toReversed() : tools) {
    const { time, holds, said } = run(tool);
    if (holds) times.get(tool).push(time);
    else {
      failures.set(tool, failures.get(tool) + 1);
      console.log(`${tool.name}, round ${round + 1}:\n${said.slice(-3000)}`);
    }
  }
}
console.log(`\n### ${TESTS} tests, ${rounds} rounds\n\n| | Median | Fastest | Slowest | Rounds that failed, or had other effects |\n|---|---|---|---|---|`);
for (const [tool, all] of times) {
  all.sort((one, other) => one - other);
  const shown = [all[all.length >> 1], all[0], all.at(-1)].map((time) => (time ? `${(time / 1000).toFixed(2)} s` : '–'));
  console.log(`| ${tool.name} | ${shown.join(' | ')} | ${failures.get(tool)} |`);
}
process.exitCode = failures.get(tools[0]) ? 1 : 0;
