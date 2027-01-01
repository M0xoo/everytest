// How long tests take that three machines share, against the same tests cut into three shards that run at the same time.
// usage: node shares.mjs <everytest binary> <folder of machines.mjs> [rounds]
import { spawn } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [everytest, folder, rounds = '10'] = process.argv.slice(2);
const all = realpathSync(mkdtempSync('/tmp/et-shares-'));

/** Tests that wait, so that the processors of this computer, which all machines have in common, do not matter. */
function project(name, times) {
  const place = join(all, name);
  mkdirSync(join(place, 'tests'), { recursive: true });
  cpSync(join(folder, 'given'), place, { recursive: true });
  writeFileSync(join(place, 'everytest.config.ts'), `import { defineConfig } from 'everytest';\nexport default defineConfig({ testDir: 'tests', workers: 2 });\n`);
  for (const [index, time] of times.entries()) {
    const tests = Array.from({ length: 5 }, (_, test) => `test('waits ${test}', () => new Promise(done => setTimeout(done, ${time})));\n`);
    writeFileSync(join(place, `tests/${String(index).padStart(2, '0')}.spec.ts`), `import { test } from 'everytest';\n${tests.join('')}`);
  }
  return place;
}

async function run(cwd, ...given) {
  const began = performance.now();
  const child = spawn(everytest, ['check', '--no-session', '--reporter=dot', ...given], { cwd, env: { ...process.env, CI: '1' }, stdio: ['ignore', 'pipe', 'pipe'] });
  let said = '';
  for (const stream of [child.stdout, child.stderr]) stream.on('data', data => (said += data));
  const code = await new Promise(done => child.on('close', done));
  if (code) throw new Error(`${given.join(' ')} ended with ${code}\n${said}`);
  return (performance.now() - began) / 1000;
}

const middle = times => times.sort((a, b) => a - b)[times.length >> 1].toFixed(2);
const files = 24;
const projects = {
  'all files as long': Array.from({ length: files }, () => 200),
  'a third of the files, one after the other, five times as long': Array.from({ length: files }, (_, index) => (index < files / 3 ? 500 : 100)),
};
for (const [name, times] of Object.entries(projects)) {
  const place = project(name.replace(/\W+/g, '-'), times);
  await run(place, '--on', 'office', '--machines', '3');
  const [shards, shared] = [[], []];
  for (let round = 0; round < Number(rounds); round++) {
    shards.push(Math.max(...(await Promise.all([1, 2, 3].map(shard => run(place, `--shard=${shard}/3`))))));
    shared.push(await run(place, '--on', 'office', '--machines', '3'));
  }
  console.log(`${name}: the slowest of 3 shards ${middle(shards)} s, 3 machines ${middle(shared)} s (middle of ${rounds})`);
}
rmSync(all, { recursive: true });
