// What waiting for a server costs that is ready at once: the old and the new build in turns.
import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
const builds = { old: process.argv[2], new: process.argv[3] };
mkdirSync('cost', { recursive: true });
const write = (name, text) => writeFileSync(`cost/${name}`, text);
write('playwright.config.ts', `export default { webServer: { command: 'node server.mjs', port: 4173 } };`);
write('server.mjs', `import { createServer } from 'node:http'; createServer((_, response) => response.end('tea')).listen(4173);`);
write('a.spec.ts', `import { test } from '@playwright/test'; test('passes', () => {});`);
const times = { old: [], new: [] };
for (let round = 0; round < 60; round++) for (const name of round % 2 ? ['old', 'new'] : ['new', 'old']) {
  const began = performance.now();
  const { status, stdout, stderr } = spawnSync(builds[name], ['check', '--no-session'], { cwd: 'cost', encoding: 'utf8' });
  if (status) throw new Error(stdout + stderr);
  times[name].push(performance.now() - began);
}
for (const [name, all] of Object.entries(times)) {
  const sorted = all.slice(2).sort((a, b) => a - b);
  console.log(name, ...[0.1, 0.5, 0.9].map((part) => `${part * 100}%: ${sorted[Math.floor(part * sorted.length)].toFixed(1)} ms`));
}
