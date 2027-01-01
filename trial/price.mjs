// The same suite in the same container by turns: its database passed through EveryTest, or reached over Docker's network.
import { execFileSync, spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
const [everytest, rounds] = [process.argv[2], Number(process.argv[3])];
const cwd = new URL('price/', import.meta.url).pathname;
const docker = (...given) => execFileSync('docker', given, { encoding: 'utf8' }).trim();
docker('run', '-d', '--rm', '--name', 'direct-db', '-e', 'POSTGRES_PASSWORD=word', '--tmpfs', '/var/lib/postgresql/data', 'postgres:17',
  '-c', 'fsync=off', '-c', 'synchronous_commit=off', '-c', 'full_page_writes=off', '-c', 'max_connections=500');
await new Promise((done) => setTimeout(done, 8000));
const address = docker('inspect', 'direct-db', '--format', '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}');
const yml = readFileSync(`${cwd}everytest.yml`, 'utf8');
const times = { passed: [], direct: [], hop: [] };
const run = (way, ...given) => {
  writeFileSync(`${cwd}everytest.yml`, yml.replace('WAY: passed', `WAY: ${way}\n    DIRECT: "postgres://postgres:word@${address}:5432/postgres"`));
  const { stdout, stderr, status } = spawnSync(everytest, ['check', ...given], { cwd, encoding: 'utf8' });
  const said = stdout + stderr;
  if (status !== 0) { console.log(said); process.exit(1); }
  return said;
};
console.log(run('passed').slice(0, 1500));
for (let round = 0; round < rounds; round++) {
  for (const way of [['passed', 'direct', 'hop'], ['hop', 'passed', 'direct'], ['direct', 'hop', 'passed']][round % 3]) {
    const [, time, unit] = run(way).match(/60 passed \(([\d.]+)(ms|s)\)/);
    times[way].push(Number(time) * (unit === 's' ? 1000 : 1));
  }
}
const middle = (all) => [...all].sort((a, b) => a - b)[Math.floor(all.length / 2)];
console.log('PRICE', JSON.stringify(times), 'middle', middle(times.direct), middle(times.hop), middle(times.passed), ...['hop', 'passed'].map((way) => `${way} ${(middle(times[way].map((time, at) => time / times.direct[at] - 1)) * 100).toFixed(1)} %`));
writeFileSync(`${cwd}everytest.config.ts`, readFileSync(`${cwd}everytest.config.ts`, 'utf8').replace('workers', "testMatch: 'one.time.ts', workers"));
for (const way of ['direct', 'hop', 'passed', 'direct', 'hop', 'passed']) console.log(run(way).match(/ONE.*/)[0]);
docker('rm', '-f', 'direct-db');
