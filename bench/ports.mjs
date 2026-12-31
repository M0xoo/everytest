// How many ports each tool leaves blocked, and whether both fail when there are few.
import { spawnSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { prepare } from './prepare.mjs';
const say = (command, ...args) => { const r = spawnSync(command, args, { encoding: 'utf8', timeout: 15_000 }); return `${r.stdout ?? ''}${r.stderr ?? ''}${r.error ?? ''}`.trim(); };
const { tools, run, end, ...rest } = await prepare('web-long', (all) => {
  const chosen = all.filter(({ name }) => ['EveryTest', 'Playwright'].includes(name));
  chosen.find(({ name }) => name === 'EveryTest').binary = realpathSync('target/release/everytest.exe');
  return chosen;
});
const { browserIn } = await import('./suites/web/suite.mjs');
const shell = browserIn('chromium_headless_shell-', '/chrome-headless-shell');
console.log('SHELL', shell.replace(/.*ms-playwright/, ''));
console.log('VERSIONINFO', say('powershell', '-NoProfile', '-Command', `(Get-Item '${shell}').VersionInfo | Format-List *`));
console.log('--version', JSON.stringify(say(shell, '--version')));
const waiting = () => say('netstat', '-ano', '-p', 'TCP').split('\n').filter((line) => /127\.0\.0\.1:4199\b/.test(line) && line.includes('TIME_WAIT')).length;
const quiet = async () => { while (waiting()) await new Promise((done) => setTimeout(done, 5000)); };
for (const ports of [16384, 1000]) {
  console.log(say('netsh', 'int', 'ipv4', 'set', 'dynamicport', 'tcp', `start=${ports === 1000 ? 40000 : 49152}`, `num=${ports}`));
  for (let round = 1; round <= 2; round++) {
    for (const tool of round % 2 ? tools : tools.toReversed()) {
      await quiet();
      const result = await run(tool, { atOnce: 4, warm: false });
      const said = result.said();
      console.log(`PORTS ${ports} round ${round} ${tool.name}: code ${result.code}, ${result.seconds.toFixed(1)} s, blocked after it ${waiting()}, ERR_ADDRESS_IN_USE ${said.match(/ERR_ADDRESS_IN_USE/g)?.length ?? 0}, ${said.match(/\d+ failed/)?.[0] ?? '0 failed'}, ${said.match(/\d+ passed/)?.[0]}`);
    }
  }
}
end();
