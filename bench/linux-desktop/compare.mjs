// The same tests with EveryTest and with dogtail, on X11: node compare.mjs <everytest> <python with dogtail> [rounds]
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';

const [everytest, python, rounds = '11'] = process.argv.slice(2);
const here = import.meta.dirname;
const TESTS = 4;
// One display and one bus for all its tests. It starts neither by itself.
const dogtail = ['xvfb-run', '-a', '-s', '-screen 0 1280x1024x24', 'dbus-run-session', '--', 'sh', '-c', 'openbox & exec "$0" dogtail_tests.py', python];
const tools = [
  { name: 'EveryTest', folder: 'everytest', command: [everytest, 'check', '--no-session'] },
  { name: 'dogtail', folder: '.', command: dogtail },
  { name: 'dogtail, without its pauses', folder: '.', command: dogtail, env: { FAST: '1' } },
];

function run({ name, folder, command, env }) {
  const began = performance.now();
  const { status, stdout, stderr } = spawnSync(command[0], command.slice(1), {
    cwd: join(here, folder), env: { ...process.env, NO_COLOR: '1', GTK_MODULES: 'gail:atk-bridge', ...env }, encoding: 'utf8',
  });
  const time = performance.now() - began;
  // Each tool's own count.
  const said = stdout + stderr;
  const passed = Number(said.match(/(\d+) passed/)?.[1] ?? (/^OK$/m.test(said) && said.match(/^Ran (\d+) tests/m)?.[1]));
  return { time, holds: status === 0 && passed === TESTS, said };
}

const times = new Map(tools.map((tool) => [tool, []]));
const failures = new Map(tools.map((tool) => [tool, 0]));
for (const tool of tools) {
  const { holds, said } = run(tool);
  if (!holds) console.log(`${tool.name}, warming up:\n${said}`);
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
console.log(`\n### ${TESTS} tests, ${rounds} rounds\n\n| | Median | Fastest | Slowest | Rounds that failed |\n|---|---|---|---|---|`);
for (const [tool, all] of times) {
  all.sort((one, other) => one - other);
  const shown = [all[all.length >> 1], all[0], all.at(-1)].map((time) => (time ? `${(time / 1000).toFixed(2)} s` : '–'));
  console.log(`| ${tool.name} | ${shown.join(' | ')} | ${failures.get(tool)} |`);
}
process.exitCode = failures.get(tools[0]) ? 1 : 0;
