// The same tests with EveryTest and with Testcontainers in Vitest: node compare.mjs <everytest> <service> <tests> first|next [rounds]
// Every round is kept in results-<service>-<tests>-<part>.json.
import { spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { join } from 'node:path';

const [everytest, service, tests, part, rounds = '7'] = process.argv.slice(2);
const here = import.meta.dirname;
const isNext = part === 'next';
const ours = { name: 'EveryTest', folder: 'everytest', command: [everytest, 'check', ...(isNext ? [] : ['--no-session'])] };
const rival = {
  name: 'Testcontainers', folder: 'testcontainers', command: [join(here, '../node_modules/.bin/vitest'), 'run'],
  env: isNext ? { REUSE: '1', TESTCONTAINERS_REUSE_ENABLE: 'true' } : {},
};
const tools = [ours, rival];

const HOW = {
  mysql: 'one container for the run, a new database with the schema for each test',
  redis: 'one container for the run, emptied after each test, so one test at a time',
  mongodb: 'one container for the run, a new database for each test',
  rabbitmq: 'one container for the run, a new queue for each test',
  kafka: 'one container for the run, a new topic for each test, no wait before a group of readers begins',
  s3: 'one container for the run, a new bucket for each test',
};
// Where the rival's test has its data.
const PLACE = {
  mysql: "address.replace(/[^/]+$/, ((await client.query('SELECT DATABASE() AS at')) as any)[0][0].at)", redis: 'address', mongodb: 'address, db.databaseName', rabbitmq: 'address, queue', kafka: 'address, topic', s3: 'address, Bucket',
};
const FIXTURE = { mysql: 'database' }[service] ?? service;

// As on a developer's computer: EveryTest keeps no session where CI is set.
delete process.env.CI;
process.env.S3_KEY = randomBytes(12).toString('hex');

function run({ name, folder, command, env }) {
  const began = performance.now();
  const { status, stdout, stderr } = spawnSync(command[0], command.slice(1), {
    cwd: join(here, service, folder), env: { ...process.env, NO_COLOR: '1', ...env, TESTS: tests }, encoding: 'utf8',
  });
  const time = performance.now() - began;
  // Each tool's own count.
  const passed = Number(stdout.match(/^\s*(?:Tests\s+)?(\d+) passed/m)?.[1]);
  if (status !== 0 || passed !== Number(tests)) throw new Error(`${name}: ${passed} passed\n${stdout}\n${stderr}`);
  return time;
}

/** Runs the same tests once with a last step, in which the service's own client reads what they wrote. */
function prove(tool) {
  const at = (file) => join(here, service, tool.folder, file);
  const isOurs = tool === ours;
  const [from, to] = isOurs ? ['orders.spec.ts', 'proof.spec.ts'] : ['orders.test.ts', 'proof.test.ts'];
  const look = `['node', '${join(here, 'look.mjs')}', '${service}', ${isOurs ? `await ${FIXTURE}.address()` : PLACE[service]}]`;
  const read = isOurs ? `(await terminal.exec(${look})).stdout` : `(await promisify(execFile)(...((all) => [all[0], all.slice(1)])(${look}))).stdout`;
  const text = readFileSync(at(from), 'utf8').replace(`({ ${FIXTURE} })`, `({ ${FIXTURE}, terminal })`);
  const end = text.lastIndexOf('  });\n}');
  const imports = `import { appendFileSync } from 'node:fs';\n${isOurs ? '' : "import { execFile } from 'node:child_process';\nimport { promisify } from 'node:util';\n"}`;
  writeFileSync(at(to), `${imports}${text.slice(0, end)}    appendFileSync('proof', ${read});\n${text.slice(end)}`);
  rmSync(at('proof'), { force: true });
  try {
    run({ ...tool, command: [...tool.command, to] });
    const seen = readFileSync(at('proof'), 'utf8').trim().split('\n').sort();
    const wanted = Array.from({ length: Number(tests) }, (_, i) => `order ${i}`).sort();
    if (seen.join('\n') !== wanted.join('\n')) throw new Error(`${tool.name}: the client of ${service} saw\n${seen.join('\n')}`);
  } finally {
    rmSync(at(to), { force: true });
    rmSync(at('proof'), { force: true });
  }
}

/** What somebody has to write, without empty lines. */
function lines({ folder }) {
  const files = folder === 'everytest' ? ['everytest.config.ts', 'orders.spec.ts'] : ['orders.test.ts', 'setup.ts', 'vitest.config.ts'];
  return files.flatMap((file) => readFileSync(join(here, service, folder, file), 'utf8').split('\n')).filter((line) => line.trim()).length;
}

const times = new Map(tools.map((tool) => [tool, []]));
// Twice, as a second run must do as much as the first.
for (const tool of [...tools, ...tools]) prove(tool);
for (const tool of tools) run(tool);
for (let round = 0; round < Number(rounds); round++) {
  for (const tool of round % 2 ? tools.toReversed() : tools) times.get(tool).push(run(tool));
}

const packages = JSON.parse(readFileSync(join(here, '../package.json'), 'utf8')).devDependencies;
const said = (command, ...given) => spawnSync(command, given, { cwd: here, encoding: 'utf8' }).stdout.trim();
const count = Number(tests);
writeFileSync(join(here, `results-${service}-${tests}-${part}.json`), `${JSON.stringify([{
  service, rival: 'Testcontainers', tests: count, mode: part,
  // EveryTest has a worker for every second processor.
  atOnce: { tool: Math.min(count, service === 'redis' ? 1 : 8), everytest: Math.min(count, Math.max(1, availableParallelism() >> 1)) },
  how: HOW[service] + (isNext ? '; its container is reused, next to the session of EveryTest' : '; no container and no session of EveryTest is running'),
  versions: { tool: `Testcontainers ${packages.testcontainers}, Vitest ${packages.vitest}`, everytest: said(everytest, '--version') },
  commit: said('git', 'rev-parse', 'HEAD'),
  seconds: { tool: times.get(rival).map((time) => time / 1000), everytest: times.get(ours).map((time) => time / 1000) },
  same: [count, count],
  effect: true,
}], null, 2)}\n`);
console.log(`\n### ${service}, ${tests} ${tests === '1' ? 'test' : 'tests'}, ${isNext ? 'run again' : 'nothing is running'}\n\n| | Median | Fastest | Slowest | Lines |\n|---|---|---|---|---|`);
for (const [tool, all] of times) {
  all.sort((a, b) => a - b);
  const [median, fastest, slowest] = [all[all.length >> 1], all[0], all.at(-1)].map((time) => `${(time / 1000).toFixed(2)} s`);
  console.log(`| ${tool.name} | ${median} | ${fastest} | ${slowest} | ${lines(tool)} |`);
}
console.log(`\nTestcontainers: ${HOW[service]}. Before that, the client of ${service} read what every test had written, in two runs of each: all of it was there.`);
spawnSync(everytest, ['stop']);
