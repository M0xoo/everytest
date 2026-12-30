// usage: node log.mjs <recipe.json> <file:title>...: what Playwright does in some tests, with times
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const [recipeFile, ...wanted] = process.argv.slice(2);
const recipe = JSON.parse(readFileSync(recipeFile, 'utf8'));
const folder = resolve('project');
mkdirSync(folder, { recursive: true });
mkdirSync('logs', { recursive: true });
const env = { ...process.env, NO_COLOR: '1', FORCE_COLOR: '0', PATH: `${folder}/node_modules/.bin:${process.env.PATH}` };
const run = (command) => {
  if (spawnSync('bash', ['-ec', command], { cwd: folder, env: { ...env, CI: '1' }, stdio: ['ignore', 'inherit', 'inherit'] }).status) throw new Error(`${command} failed`);
};
run(`git init -q . && git fetch -q --depth=1 https://github.com/${recipe.repo} ${recipe.commit} && git checkout -q FETCH_HEAD`);
for (const command of [...recipe.install, 'npx playwright install chromium']) run(command);
delete env.CI;
const told = ({ method, params = {} }) => {
  if (method === 'Input.dispatchMouseEvent') return `mouse ${params.type}`;
  if (method === 'Input.insertText' || method === 'Input.dispatchKeyEvent') return `keys ${params.type ?? 'text'}`;
  if (method === 'DOM.setFileInputFiles') return 'files are set';
  if (method === 'Page.navigate') return `goto ${params.url}`;
  if (method === 'Page.navigatedWithinDocument') return `ADDRESS changed in the page ${params.url}`;
  if (method === 'Page.frameNavigated') return `DOCUMENT ${params.frame?.url}`;
  if (method === 'Page.lifecycleEvent' && /^(load|DOMContentLoaded)$/.test(params.name)) return `event ${params.name}`;
  if (method === 'Network.requestWillBeSent') return `request ${params.request?.method} ${params.request?.url.slice(0, 110)}`;
  if (method === 'Network.loadingFinished') return `answered ${params.requestId}`;
  if (method === 'Runtime.callFunctionOn') return `look ${(params.functionDeclaration ?? '').replace(/\s+/g, ' ').slice(0, 60)} ${JSON.stringify(params.arguments ?? []).slice(0, 260)}`;
};
for (let round = 1; round <= 3; round++) for (const one of wanted) {
  const at = one.indexOf(':');
  spawnSync('bash', ['-c', 'fuser -k 3000/tcp; sleep 1']);
  const args = ['test', one.slice(0, at), '-g', one.slice(at + 1), '--retries=0', '--workers=1', '--repeat-each=2', '--reporter=line'];
  const { stdout, stderr, status } = spawnSync('playwright', args, { cwd: folder, encoding: 'utf8', maxBuffer: 1 << 30, timeout: 5 * 60_000, env: { ...env, DEBUG: 'pw:protocol,pw:api' } });
  const text = stderr + stdout;
  writeFileSync(`logs/${one.replace(/\W+/g, '-')}-${round}.log`, text);
  console.log(`\n=== round ${round} ${one}: ended with ${status}`);
  let began;
  for (const line of text.split('\n')) {
    const found = /^\s*(\d{4}-\S+Z) pw:(protocol|api) (.*)$/.exec(line);
    if (!found) continue;
    const time = Date.parse(found[1]);
    began ??= time;
    let what;
    if (found[2] === 'api') what = `api ${found[3].slice(0, 200)}`;
    else {
      const start = found[3].indexOf('{');
      try { what = told(JSON.parse(found[3].slice(start))); } catch { continue; }
    }
    if (what) console.log(`${String(time - began).padStart(6)} ${what}`);
  }
}
process.exit();
