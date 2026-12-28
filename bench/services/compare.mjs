// The same tests with EveryTest and with Testcontainers in Vitest: node compare.mjs <everytest> <tests> first|next [rounds]
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const [everytest, tests, part, rounds = '11'] = process.argv.slice(2);
const here = import.meta.dirname;
const vitest = [join(here, 'node_modules/.bin/vitest'), 'run'];
const REUSE = { REUSE: '1', TESTCONTAINERS_REUSE_ENABLE: 'true' };

const first = [
  { name: 'EveryTest', folder: 'everytest', command: [everytest, 'check', '--no-session'] },
  { name: 'Testcontainers, a snapshot', folder: 'snapshot', command: vitest },
  { name: 'Testcontainers, a template by hand', folder: 'template', command: vitest },
];
const next = [
  { name: 'EveryTest, its session', folder: 'everytest', command: [everytest, 'check'] },
  { name: 'Testcontainers, a template by hand, reused', folder: 'template', command: vitest, env: REUSE },
];

// As on a developer's computer: EveryTest keeps no session where CI is set.
delete process.env.CI;

function run({ name, folder, command, env }) {
  const began = performance.now();
  const { status, stdout, stderr } = spawnSync(command[0], command.slice(1), {
    cwd: join(here, folder), env: { ...process.env, NO_COLOR: '1', ...env, TESTS: tests }, encoding: 'utf8',
  });
  const time = performance.now() - began;
  // Each tool's own count.
  const passed = Number(stdout.match(/^\s*(?:Tests\s+)?(\d+) passed/m)?.[1]);
  if (status !== 0 || passed !== Number(tests)) throw new Error(`${name}: ${passed} passed\n${stdout}\n${stderr}`);
  return time;
}

function compare(title, tools) {
  const times = new Map(tools.map((tool) => [tool, []]));
  for (const tool of tools) run(tool);
  for (let round = 0; round < Number(rounds); round++) {
    const order = round % 2 ? tools.toReversed() : tools;
    for (const tool of order) times.get(tool).push(run(tool));
  }
  console.log(`\n### ${title}\n\n| | Median | Fastest | Slowest | Lines |\n|---|---|---|---|---|`);
  for (const [{ name, folder }, all] of times) {
    all.sort((a, b) => a - b);
    const [median, fastest, slowest] = [all[all.length >> 1], all[0], all.at(-1)].map((time) => `${(time / 1000).toFixed(2)} s`);
    console.log(`| ${name} | ${median} | ${fastest} | ${slowest} | ${lines(folder)} |`);
  }
}

/** What somebody has to write, without empty lines. */
function lines(folder) {
  const files = { everytest: ['everytest.config.ts', 'orders.spec.ts'], snapshot: ['orders.test.ts'], template: ['orders.test.ts', 'setup.ts', 'vitest.config.ts'] };
  return files[folder].flatMap((file) => readFileSync(join(here, folder, file), 'utf8').split('\n')).filter((line) => line.trim()).length;
}

const kind = `${tests} ${tests === '1' ? 'test' : 'tests'}`;
if (part === 'first') compare(`${kind}, nothing is running`, first);
else compare(`${kind}, run again`, next);
spawnSync(everytest, ['stop']);
