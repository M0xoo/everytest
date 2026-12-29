// usage: node look.mjs <recipe.json> <binary> <what to run...>: single tests of a project and probes of our own, with everything EveryTest says
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';

const [recipeFile, binary, ...wanted] = process.argv.slice(2);
const recipe = JSON.parse(readFileSync(recipeFile, 'utf8'));
const checkout = resolve('project');
const folder = join(checkout, recipe.folder ?? '');
mkdirSync(checkout, { recursive: true });
const env = { ...process.env, CI: '1', NO_COLOR: '1', FORCE_COLOR: '0', COREPACK_ENABLE_DOWNLOAD_PROMPT: '0', ...recipe.env };
const programs = [];
for (let at = folder; at.startsWith(checkout); at = dirname(at)) programs.push(join(at, 'node_modules/.bin'));
env.PATH = [...programs, env.PATH].join(':');
const run = (command, cwd, more = {}) => spawnSync('bash', ['-c', command], { cwd, env: { ...env, ...more }, stdio: ['ignore', 'inherit', 'inherit'], timeout: 15 * 60_000 }).status;
for (const command of [`git init -q . && git fetch -q --depth=1 https://github.com/${recipe.repo} ${recipe.commit} && git checkout -q FETCH_HEAD`]) if (run(command, checkout)) process.exit(1);
for (const command of [...recipe.install, 'npx playwright install chromium']) if (run(command, folder)) process.exit(1);
cpSync(...(recipe.probe ? [recipe.probe[0], join(folder, recipe.probe[1])] : ['trial/probe', join(folder, 'probe')]), { recursive: true });
const args = '--retries=0 --workers=1 --reporter=list';
for (const what of wanted) {
  console.log(`\n##### Playwright: ${what}`);
  // The pause is EveryTest's alone, and Playwright has run these without it.
  if (process.env.EVERYTEST_TRIAL_PAUSE !== '1') run(`playwright test ${what} ${args}`, folder);
  for (const one of binary.split(',')) {
    console.log(`\n##### EveryTest ${one}: ${what}`);
    run('fuser -k 3001/tcp; sleep 1', folder);
    run(`${resolve(`built/${one}/everytest`)} check --no-session ${what} ${args}`, folder);
  }
}
