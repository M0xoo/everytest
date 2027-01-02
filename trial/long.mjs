// The long suite, tools in turns. usage: long.mjs <rounds> <folder of builds> <browser> ; in a folder with `long`.
import { spawnSync } from 'node:child_process';
const [rounds, builds, shell] = process.argv.slice(2), all = {}, tools = ['playwright', 'main', 'still'];
const middle = (l) => { const s = [...l].sort((a, b) => a - b); return (s[(s.length - 1) >> 1] + s[s.length >> 1]) / 2; };
const count = (suite) => (suite.specs ?? []).filter((spec) => spec.ok).length + (suite.suites ?? []).reduce((sum, one) => sum + count(one), 0);
let expected;
for (let round = 0; round < rounds; round++) for (let i = 0; i < tools.length; i++) {
  const tool = tools[(i + round) % tools.length];
  const [command, ...args] = tool === 'playwright' ? ['npx', 'playwright', 'test', '--workers', '1'] : [`${builds}/${tool}/everytest`, 'check', '--no-session', '-j', '1'];
  const from = performance.now(), run = spawnSync(command, [...args, '--reporter=json'], { cwd: 'long', env: { ...process.env, EVERYTEST_CHROMIUM: shell }, maxBuffer: 1 << 28, encoding: 'utf8' });
  const took = (performance.now() - from) / 1000, passed = count({ suites: JSON.parse(run.stdout).suites });
  expected ??= passed;
  console.log(round, tool, took.toFixed(2), passed); if (passed !== expected || !passed) { console.log(run.stderr.slice(-2000)); process.exitCode = 1; }
  (all[tool] ??= []).push(took);
}
console.log('\n| long suite, whole run | median s | rounds | a test less than main, ms |\n|---|---|---|---|');
for (const tool of tools) { const less = all[tool].map((took, round) => (all.main[round] - took) / expected * 1000); console.log(`| ${tool} | ${middle(all[tool]).toFixed(2)} | ${all[tool].map((n) => n.toFixed(1)).join(' ')} | ${middle(less).toFixed(1)} (${Math.min(...less).toFixed(1)}..${Math.max(...less).toFixed(1)}) |`); }
