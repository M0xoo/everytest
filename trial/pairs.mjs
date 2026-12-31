// What one more process costs: the same small project, by turns with both builds.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
mkdirSync('/tmp/pairs', { recursive: true });
writeFileSync('/tmp/pairs/everytest.yml', "sandbox:\n  env: { A: b }\n");
writeFileSync('/tmp/pairs/a.spec.ts', "import { test } from 'everytest';\ntest('one', () => {});\n");
const took = { before: [], after: [] };
const once = which => {
  const began = performance.now();
  execFileSync(`/tmp/${which}/everytest`, ['check'], { cwd: '/tmp/pairs', env: { ...process.env, CI: '', XDG_CACHE_HOME: `/tmp/pairs-${which}` }, stdio: 'pipe' });
  return performance.now() - began;
};
for (const which of ['before', 'after']) for (let i = 0; i < 3; i++) once(which);
for (let i = 0; i < 40; i++) for (const which of i % 2 ? ['before', 'after'] : ['after', 'before']) took[which].push(once(which));
const at = (all, part) => all.toSorted((a, b) => a - b)[Math.floor(all.length * part)].toFixed(1);
for (const [which, all] of Object.entries(took)) console.log(`PAIRS ${which}: median ${at(all, 0.5)} ms, quarters ${at(all, 0.25)} to ${at(all, 0.75)} ms`);
console.log(`PAIRS difference: median ${at(took.after.map((ms, i) => ms - took.before[i]), 0.5)} ms`);
