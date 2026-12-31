// Trial: builds in turns on one machine. node turns.mjs noisy|session MINUTES NAME...
import { spawn, spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
const [kind, minutes, ...names] = process.argv.slice(2);
const program = (name) => resolve('out', name, 'everytest.exe');
const env = { ...process.env, NO_COLOR: '1' };
// where it is set there are no sessions
delete env.CI;
if (kind === 'restless') env.RESTLESS = '1';
const flags = kind !== 'session'
  ? ['check', '--no-session', 'overtakes.spec.ts']
  : ['check', '--workers=4', '--repeat-each=8', '--grep', 'has typed only once', 'order.spec.ts'];
const got = Object.fromEntries(names.map((name) => [name, { rounds: 0, passed: 0, failed: 0, clicks: 0, overtaken: 0, click: 0 }]));
const end = Date.now() + minutes * 60_000;
for (let round = 0; Date.now() < end; round++) {
  for (let turn = 0; turn < names.length; turn++) {
    const name = names[(turn + round) % names.length];
    const session = kind === 'session' && spawn(program(name), ['session'], { env, stdio: 'ignore' });
    if (session) await new Promise((done) => setTimeout(done, 1500));
    const { stdout, stderr, status } = spawnSync(program(name), flags, { encoding: 'utf8', timeout: 200_000, env });
    if (session) spawnSync(program(name), ['stop', '--all'], { env });
    const said = `${stdout}${stderr}`;
    const sum = got[name];
    sum.rounds++;
    sum.passed += +(said.match(/(\d+) passed/)?.[1] ?? 0);
    sum.failed += +(said.match(/(\d+) failed/)?.[1] ?? 0);
    const [, clicks = 0, overtaken = 0, ms = 0] = said.match(/COUNT (\d+) clicks, (\d+) overtaken, (\d+) ms/) ?? [];
    sum.clicks += +clicks; sum.overtaken += +overtaken; sum.click += +ms;
    if (status !== 0) console.log(`${name}: code ${status}\n${said.slice(0, sum.failed < 4 ? 3500 : 200)}`);
  }
}
for (const [name, { rounds, passed, failed, clicks, overtaken, click }] of Object.entries(got)) {
  console.log(`SUM ${kind} ${name}: ${rounds} rounds, ${passed} passed, ${failed} failed${clicks ? `, ${overtaken} of ${clicks} clicks overtaken, ${(click / clicks).toFixed(1)} ms a click` : ''}`);
}
if (!Object.values(got).some(({ passed, failed }) => passed + failed)) process.exit(1);
