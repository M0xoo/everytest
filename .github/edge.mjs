import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
const { chromium } = createRequire(process.cwd() + '/')('playwright-core');
const channel = process.argv[2];
const began = Date.now();
const timed = async (name, work) => {
  const start = performance.now();
  const result = await work();
  times.push(`${name} ${Math.round(performance.now() - start)}`);
  return result;
};
let times = [];
for (let round = 1; round <= 12 && Date.now() - began < 90_000; round++) {
  times = [];
  const browser = await timed('launch', () => chromium.launch({ channel }));
  if (round === 1) {
    const list = "Get-CimInstance Win32_Process -Filter \"Name = 'msedge.exe'\" | Where-Object { $_.CommandLine -notmatch '--type=' } | ForEach-Object { $_.CommandLine }";
    console.log(execFileSync('powershell', ['-NoProfile', '-Command', list]).toString());
  }
  for (let turn = 0; turn < 3; turn++) {
    const context = await timed('context', () => browser.newContext());
    const page = await timed('page', () => context.newPage());
    await timed('evaluate', () => page.evaluate(() => 1));
    await timed('blank', () => page.goto('about:blank'));
    await timed('close', () => context.close());
  }
  await timed('end', () => browser.close());
  console.log(round, times.join('  '));
}
times = [];
for (let round = 1; round <= 4; round++) {
  await timed('six at once', () => Promise.all(Array.from({ length: 6 }, async () => {
    const browser = await chromium.launch({ channel });
    await timed('page of six', async () => (await browser.newPage()).evaluate(() => 1));
    await browser.close();
  })));
}
console.log(times.join('  '));
