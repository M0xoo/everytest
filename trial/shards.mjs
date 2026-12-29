// usage: node shards.mjs <recipe.json> <name=binary>...: which tests each shard has, in Playwright and with each binary
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';

const [recipeFile, ...given] = process.argv.slice(2);
const recipe = JSON.parse(readFileSync(recipeFile, 'utf8'));
const checkout = resolve('project');
const folder = join(checkout, recipe.folder ?? '');
mkdirSync(checkout, { recursive: true });
const env = { ...process.env, CI: '1', NO_COLOR: '1', FORCE_COLOR: '0', COREPACK_ENABLE_DOWNLOAD_PROMPT: '0', ...recipe.env };
const programs = [];
for (let at = folder; at.startsWith(checkout); at = dirname(at)) programs.push(join(at, 'node_modules/.bin'));
env.PATH = [...programs, env.PATH].join(':');
const run = (command, cwd) => {
  if (spawnSync('bash', ['-ec', command], { cwd, env, stdio: ['ignore', 'inherit', 'inherit'] }).status) throw new Error(`${command} failed`);
};
run(`git init -q . && git fetch -q --depth=1 https://github.com/${recipe.repo} ${recipe.commit} && git checkout -q FETCH_HEAD`, checkout);
for (const command of recipe.install) run(command, folder);
const version = JSON.parse(spawnSync('node', ['-p', "JSON.stringify(require('@playwright/test/package.json').version)"], { cwd: folder, encoding: 'utf8' }).stdout);
const all = (suite, titles = []) => [
  ...(suite.specs ?? []).flatMap((spec) => spec.tests.map((test) => [test.projectName, spec.file, ...titles, spec.title].join(' > '))),
  ...(suite.suites ?? []).flatMap((inner) => all(inner, [...titles, inner.title])),
];
const list = (command, shard) => {
  const file = resolve('list.json');
  const { stdout, stderr } = spawnSync(command[0], [...command.slice(1), '--list', '--reporter=json', `--shard=${shard}`, ...(recipe.projects ?? []).map((name) => `--project=${name}`)], { cwd: folder, encoding: 'utf8', maxBuffer: 1 << 30, env: { ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: file } });
  try {
    return JSON.parse(readFileSync(file, 'utf8')).suites.flatMap((suite) => all(suite)).sort();
  } catch {
    console.log((stdout + stderr).slice(-800));
    return [];
  } finally {
    spawnSync('rm', ['-f', file]);
  }
};
console.log(`SHARDS ${recipe.repo}, Playwright ${version}`);
for (const total of [2, 3, 4, 7]) for (let part = 1; part <= total; part++) {
  const shard = `${part}/${total}`;
  const theirs = list(['playwright', 'test'], shard);
  const said = given.map((one) => {
    const [name, binary] = one.split('=');
    const ours = list([resolve(binary), 'check'], shard);
    const [more, less] = [ours.filter((test) => !theirs.includes(test)), theirs.filter((test) => !ours.includes(test))];
    return `${name} ${ours.length}${more.length || less.length ? ` (${more.length} more, ${less.length} missing: ${[...more, ...less][0]})` : ' the same'}`;
  });
  console.log(`SHARDS ${shard}: Playwright ${theirs.length}, ${said.join(', ')}`);
}
