// Trial: builds in turns on one machine, idle and busy. node turns.mjs MINUTES NAME...
import { spawn, spawnSync } from 'node:child_process';
import { availableParallelism } from 'node:os';
import { resolve } from 'node:path';
const [minutes, ...names] = process.argv.slice(2);
const got = {};
const end = Date.now() + minutes * 60_000;
for (let round = 0; Date.now() < end; round++) {
  const mode = round % 2 ? 'busy' : 'idle';
  const load = mode === 'busy' ? Array.from({ length: availableParallelism() }, () => spawn(process.execPath, ['-e', 'for (;;);'])) : [];
  for (let turn = 0; turn < names.length; turn++) {
    const name = names[(turn + (round >> 1)) % names.length];
    for (const spec of ['overtakes.spec.ts', 'order.spec.ts']) {
      const began = performance.now();
      const { stdout, stderr, status } = spawnSync(resolve('out', name, 'everytest.exe'), ['check', '--no-session', spec], { encoding: 'utf8', timeout: 120_000, env: { ...process.env, NO_COLOR: '1' } });
      const said = `${stdout}${stderr}`;
      const sum = (got[`${mode} ${spec} ${name}`] ??= { rounds: 0, red: 0, clicks: 0, overtaken: 0, click: 0, times: [] });
      sum.rounds++;
      sum.red += status !== 0;
      sum.times.push(Math.round(performance.now() - began));
      const [, clicks = 0, overtaken = 0, ms = 0] = said.match(/COUNT (\d+) clicks, (\d+) overtaken, (\d+) ms/) ?? [];
      sum.clicks += +clicks; sum.overtaken += +overtaken; sum.click += +ms;
      if (status !== 0 && sum.red < 3) console.log(`${mode} ${spec} ${name}: code ${status}\n${said.slice(0, 2500)}`);
    }
  }
  for (const process of load) process.kill();
}
for (const [name, { rounds, red, clicks, overtaken, click, times }] of Object.entries(got)) {
  times.sort((a, b) => a - b);
  console.log(`SUM ${name}: ${rounds} rounds, ${red} red, ${overtaken} of ${clicks} clicks overtaken${clicks ? `, ${(click / clicks).toFixed(1)} ms a click` : ''}, median ${times[times.length >> 1]} ms`);
}
if (!Object.values(got).some(({ clicks }) => clicks)) process.exit(1);
