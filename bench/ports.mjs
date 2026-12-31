// Trial: whose fault ERR_ADDRESS_IN_USE is. One tool per machine, and connections of a third program beside it.
import { spawn, spawnSync } from 'node:child_process';
import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { prepare } from './prepare.mjs';
const job = process.env.SUITE;
const say = (command, ...args) => spawnSync(command, args, { encoding: 'utf8', timeout: 30_000, maxBuffer: 1 << 27 }).stdout?.trim() ?? '';
const { tools: [tool], run, end } = await prepare('web-long', (all) => {
  const one = all.find(({ name }) => name === (job === 'playwright' ? 'Playwright' : 'EveryTest'));
  if (one.name === 'EveryTest') one.binary = realpathSync('target/release/everytest.exe');
  return [one];
});
if (job === 'orderly') {
  const file = join(tool.at, 'playwright.config.ts');
  const text = readFileSync(file, 'utf8');
  const changed = text.replace("use: { baseURL:", "use: { launchOptions: { args: ['--disable-features=TcpPortRandomizationWin'] }, baseURL:");
  if (changed === text) throw new Error('the config is not as expected');
  writeFileSync(file, changed);
}
console.log(say('cmd', '/c', 'ver'), '\n', say('netsh', 'int', 'ipv4', 'show', 'excludedportrange', 'protocol=tcp'));
// 0x3005 is SO_RANDOMIZE_PORT, which Chromium sets too.
const probe = spawn('powershell', ['-NoProfile', '-Command', `
  $ok = 0; $bad = 0
  while ($true) {
    $s = New-Object Net.Sockets.Socket('InterNetwork', 'Stream', 'Tcp')
    try { $s.SetSocketOption('Socket', 0x3005, 1); $s.Connect('127.0.0.1', 4199); $ok++ }
    catch { $bad++; [Console]::WriteLine('PROBE ' + (Get-Date).ToUniversalTime().ToString('HH:mm:ss') + ' failed: ' + $_.Exception.InnerException.SocketErrorCode + ' after ' + $ok + ' that worked, ' + $bad + ' failed') }
    $s.Dispose(); Start-Sleep -Milliseconds 100
    if (($ok + $bad) % 3000 -eq 0) { [Console]::WriteLine('PROBE so far ' + $ok + ' worked, ' + $bad + ' failed') }
  }`], { stdio: ['ignore', 'inherit', 'inherit'] });
const until = Date.now() + 40 * 60_000;
let runs = 0, red = 0, tests = 0;
while (Date.now() < until) {
  const result = await run(tool, { atOnce: 4, warm: false, pause: 200 });
  const said = result.said().replaceAll(/\x1b\[[\d;]*m/g, '');
  const failed = Number(/(\d+) failed/.exec(said)?.[1] ?? 0);
  const lines = say('netstat', '-ano', '-p', 'TCP').split('\n');
  const waits = lines.filter((line) => line.includes('TIME_WAIT'));
  runs++; red += failed ? 1 : 0; tests += failed;
  console.log(`PORTS ${job} run ${runs} ended ${new Date().toISOString().slice(11, 19)}: ${result.seconds.toFixed(1)} s, ${failed} failed, waiting ${waits.length}, of these to the app ${waits.filter((line) => line.includes(':4199')).length}, all ${lines.length}`);
  if (failed) {
    console.log([...new Set(said.match(/net::ERR_\w+[^\n]*|✗[^\n]*|✘[^\n]*/g))].slice(0, 30).join('\n'));
    console.log('BOUND', say('powershell', '-NoProfile', '-Command', 'Get-NetTCPConnection | Group-Object State, OwningProcess | Sort-Object Count -Descending | Select-Object -First 8 | ForEach-Object { "$($_.Count) $($_.Name)" }'));
  }
}
probe.kill();
console.log(`SUMS ${job}: ${runs} runs, ${red} red, ${tests} tests failed`);
end();
