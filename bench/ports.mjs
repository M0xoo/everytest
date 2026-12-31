// Trial: how often a page cannot be opened, run after run without a pause; or what a kept session costs.
import { spawnSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { prepare } from './prepare.mjs';
const job = process.env.SUITE;
const say = (command, ...args) => spawnSync(command, args, { encoding: 'utf8', timeout: 15_000 }).stdout?.trim() ?? '';
const { tools, run, end } = await prepare(job === 'kept' ? 'web' : 'web-long', (all) => {
  const chosen = all.filter(({ name }) => name === 'EveryTest' || (name === 'Playwright' && job !== 'kept'));
  chosen.find(({ name }) => name === 'EveryTest').binary = realpathSync('target/release/everytest.exe');
  return chosen;
});
const until = Date.now() + 20 * 60_000;
if (job === 'kept') {
  for (let round = 0; round <= 12; round++) {
    for (const atOnce of [1, 4]) {
      for (const warm of round % 2 ? [true, false] : [false, true]) {
        const result = await run(tools[0], { atOnce, warm });
        const said = result.said().replaceAll(/\x1b\[[\d;]*m/g, '');
        const tests = [...said.matchAll(/✓.* (\d+(?:\.\d+)?)(ms|s)$/gm)].map(([, number, unit]) => Math.round(number * (unit === 's' ? 1000 : 1)));
        console.log(`KEPT round ${round} ${warm ? 'next ' : 'first'} ${atOnce} at once: ${(result.seconds * 1000).toFixed()} ms, says ${/passed \((.*?)\)/.exec(said)?.[1]}, tests ${tests.join(' ')}`);
        if (round === 1) console.log(said);
      }
    }
  }
} else {
  if (job === 'few') console.log(say('netsh', 'int', 'ipv4', 'set', 'dynamicport', 'tcp', 'start=50000', 'num=6000'));
  console.log(say('netsh', 'int', 'ipv4', 'show', 'dynamicport', 'tcp'));
  const sums = {};
  for (let round = 1; Date.now() < until; round++) {
    for (const tool of round % 2 ? tools : tools.toReversed()) {
      const result = await run(tool, { atOnce: 4, warm: tool.name === 'EveryTest' && round % 4 > 1 });
      const lines = say('netstat', '-ano', '-p', 'TCP').split('\n').filter((line) => line.includes('127.0.0.1:4199') && line.includes('TIME_WAIT'));
      const ports = lines.map((line) => Number(/127\.0\.0\.1:(?!4199\b)(\d+)/.exec(line)?.[1]));
      const said = result.said();
      const failed = Number(/(\d+) failed/.exec(said)?.[1] ?? 0);
      const inUse = said.match(/page\.goto.*ERR_ADDRESS_IN_USE/g)?.length ?? 0;
      const sum = (sums[tool.name] ??= { runs: 0, failed: 0, redRuns: 0 });
      sum.runs++; sum.failed += failed; sum.redRuns += failed ? 1 : 0;
      console.log(`PORTS ${job} round ${round} ${tool.name}: ${result.seconds.toFixed(1)} s, ${failed} failed, ERR_ADDRESS_IN_USE lines ${inUse}, blocked ${lines.length}, from ${Math.min(...ports)} to ${Math.max(...ports)}`);
      if (failed && !inUse) console.log(said.slice(-3000));
    }
  }
  console.log('SUMS', job, JSON.stringify(sums));
}
end();
