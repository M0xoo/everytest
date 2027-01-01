// The same tests with EveryTest and with Testcontainers in Vitest: node compare.mjs <everytest> <tests> first|next [rounds]
// Every round is kept in results-<tests>-<part>.json.
import { spawnSync } from 'node:child_process';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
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

const HOW = {
  snapshot: 'one container for the file, put back to its snapshot after each test',
  template: 'one container for the run, a copy of a template database for each test',
};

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

/** Runs the same tests once with a last step, in which psql reads what they wrote. */
function prove({ name, folder, command, env }) {
  const at = (file) => join(here, folder, file);
  const isOurs = folder === 'everytest';
  const [from, to] = isOurs ? ['orders.spec.ts', 'proof.spec.ts'] : ['orders.test.ts', 'proof.test.ts'];
  const address = { everytest: 'await database.address()', snapshot: 'container.getConnectionUri()', template: 'address.replace(/[^/]+$/, client.database!)' }[folder];
  const psql = `['psql', ${address}, '-XAtc', "SELECT string_agg(customer || ' ' || total, ',' ORDER BY id) FROM orders"]`;
  const read = isOurs ? `(await terminal.exec(${psql})).stdout` : `execFileSync(...((all) => [all[0], all.slice(1)])(${psql}))`;
  const text = readFileSync(at(from), 'utf8').replace('({ database })', '({ database, terminal })');
  const end = text.lastIndexOf('  });\n}');
  const imports = `import { appendFileSync } from 'node:fs';\n${isOurs ? '' : "import { execFileSync } from 'node:child_process';\n"}`;
  writeFileSync(at(to), `${imports}${text.slice(0, end)}    appendFileSync('proof', ${read});\n${text.slice(end)}`);
  rmSync(at('proof'), { force: true });
  try {
    run({ name, folder, command: [...command, to], env });
    const seen = readFileSync(at('proof'), 'utf8').trim().split('\n').sort();
    const wanted = Array.from({ length: Number(tests) }, (_, i) => `1 ${i},1 7`).sort();
    if (seen.join('\n') !== wanted.join('\n')) throw new Error(`${name}: psql saw\n${seen.join('\n')}`);
  } finally {
    rmSync(at(to), { force: true });
    rmSync(at('proof'), { force: true });
  }
}

function compare(title, tools) {
  const times = new Map(tools.map((tool) => [tool, []]));
  // Twice, as a second run must do as much as the first.
  for (const tool of [...tools, ...tools]) prove(tool);
  for (const tool of tools) run(tool);
  for (let round = 0; round < Number(rounds); round++) {
    const order = round % 2 ? tools.toReversed() : tools;
    for (const tool of order) times.get(tool).push(run(tool));
  }
  keep(times);
  console.log(`\n### ${title}\n\n| | Median | Fastest | Slowest | Lines |\n|---|---|---|---|---|`);
  for (const [{ name, folder }, all] of times) {
    all.sort((a, b) => a - b);
    const [median, fastest, slowest] = [all[all.length >> 1], all[0], all.at(-1)].map((time) => `${(time / 1000).toFixed(2)} s`);
    console.log(`| ${name} | ${median} | ${fastest} | ${slowest} | ${lines(folder)} |`);
  }
  console.log('\nBefore that, psql read what every test had written, in two runs of each: all of it was there.');
}

/** Each rival next to EveryTest. A tool that failed a test, or did not write its rows, has ended all this before. */
function keep(times) {
  const packages = JSON.parse(readFileSync(join(here, 'package.json'), 'utf8')).devDependencies;
  const said = (command, ...given) => spawnSync(command, given, { cwd: here, encoding: 'utf8' }).stdout.trim();
  const seconds = (all) => all.map((time) => time / 1000);
  const count = Number(tests);
  const [[, ours], ...rivals] = times;
  const results = rivals.map(([{ folder, env }, all]) => ({
    rival: folder === 'snapshot' ? 'Testcontainers, snapshot' : 'Testcontainers, template by hand',
    tests: count,
    mode: part,
    // EveryTest has a worker for every second processor.
    atOnce: { tool: Math.min(count, folder === 'snapshot' ? 1 : 8), everytest: Math.min(count, Math.max(1, availableParallelism() >> 1)) },
    how: HOW[folder] + (env ? '; its container is reused, next to the session of EveryTest' : '; no container and no session of EveryTest is running'),
    versions: { tool: `Testcontainers ${packages['@testcontainers/postgresql']}, Vitest ${packages.vitest}`, everytest: said(everytest, '--version') },
    commit: said('git', 'rev-parse', 'HEAD'),
    seconds: { tool: seconds(all), everytest: seconds(ours) },
    same: [count, count],
    effect: true,
  }));
  writeFileSync(join(here, `results-${tests}-${part}.json`), `${JSON.stringify(results, null, 2)}\n`);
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
