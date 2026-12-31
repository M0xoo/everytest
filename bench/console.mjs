// Trial: why a kept session is slower than a first run on Windows.
import { spawn, spawnSync } from 'node:child_process';
import { closeSync, mkdirSync, openSync, readFileSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { prepare } from './prepare.mjs';
const { tools: [us], run, end } = await prepare('web', (all) => {
  const one = all.find(({ name }) => name === 'EveryTest');
  one.binary = realpathSync(process.env.BUILD);
  return [one];
});
const { browserIn } = await import('./suites/web/suite.mjs');
const EVERYTEST_CHROMIUM = browserIn('chromium_headless_shell-', '/chrome-headless-shell');
const env = { ...process.env, NO_COLOR: '1', EVERYTEST_CHROMIUM, XDG_CACHE_HOME: us.cache };
for (const name of ['CI', 'GITHUB_ACTIONS']) delete env[name];
const conhosts = () => (spawnSync('tasklist', ['/FO', 'CSV', '/NH'], { encoding: 'utf8' }).stdout.match(/conhost/g) ?? []).length;
let number = 0;
async function once(warm, { detached = false, pause = 1000, atOnce = 4 }) {
  const folder = join(us.at, '..', `why-${number++}`);
  mkdirSync(folder);
  const log = openSync(join(folder, 'log'), 'w');
  await sleep(pause);
  const began = performance.now();
  const child = spawn(us.binary, ['check', ...(warm ? [] : ['--no-session']), '-j', String(atOnce), '--reporter', 'list'], { cwd: us.at, env, detached, stdio: ['ignore', log, log] });
  const code = await new Promise((done) => child.on('exit', done));
  const took = performance.now() - began;
  closeSync(log);
  const said = readFileSync(join(folder, 'log'), 'utf8');
  if (code) console.log(said.slice(-2000));
  return { took, tests: [...said.matchAll(/✓.* (\d+(?:\.\d+)?)(ms|s)$/gm)].map(([, n, unit]) => Math.round(n * (unit === 's' ? 1000 : 1))) };
}
const ways = {
  'first run': [false, {}],
  'kept session': [true, {}],
};
const seen = Object.fromEntries(Object.keys(ways).map((name) => [name, { took: [], tests: [] }]));
await once(true, {});
console.log('WHY', process.env.BUILD, 'windows of our programs while a session waits:', JSON.stringify(spawnSync('powershell', ['-NoProfile', '-Command', 'Get-Process | Where-Object { $_.MainWindowHandle -ne 0 } | ForEach-Object { "$($_.Name) $($_.Path)" }'], { encoding: 'utf8' }).stdout));
for (let round = 0; round <= 10; round++) {
  const names = Object.keys(ways);
  for (const [i] of names.entries()) {
    const name = names[(i + round) % names.length];
    const { took, tests } = await once(...ways[name]);
    if (round) { seen[name].took.push(Math.round(took)); seen[name].tests.push(tests); }
  }
}
const median = (all) => all.toSorted((a, b) => a - b)[all.length >> 1];
for (const [name, { took, tests }] of Object.entries(seen)) {
  console.log(`WHY ${process.env.BUILD} ${name}: median ${median(took)} ms, each ${took.join(' ')}; test by test ${tests[0].map((_, i) => median(tests.map((all) => all[i] ?? 0))).join(' ')}`);
}
console.log('WHY conhost.exe while a session waits:', conhosts());
end();
