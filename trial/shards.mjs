// usage: node shards.mjs <recipe.json> <name=binary>...: which tests each shard has, in Playwright and with each binary
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';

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
  ...(suite.specs ?? []).flatMap((spec) => spec.tests.map(() => [`${basename(spec.file)}:${spec.line}`, ...titles, spec.title].join(' › '))),
  ...(suite.suites ?? []).flatMap((inner) => all(inner, [...titles, inner.title])),
];
const start = (command, shard, more) => spawnSync(command[0], [...command.slice(1), '--list', ...more, `--shard=${shard}`, ...(recipe.projects ?? []).map((name) => `--project=${name}`)], { cwd: folder, encoding: 'utf8', maxBuffer: 1 << 30, env });
const theirList = (shard) => {
  const { stdout, stderr } = start(['playwright', 'test'], shard, ['--reporter=json']);
  try {
    return JSON.parse(stdout.slice(stdout.indexOf('{'))).suites.flatMap((suite) => all(suite)).sort();
  } catch {
    console.log((stdout + stderr).slice(-800));
    return [];
  }
};
const ourList = (binary, shard) => {
  const { stdout, stderr } = start([resolve(binary), 'check'], shard, []);
  const tests = stdout.split('\n').filter((line) => / › /.test(line)).map((line) => line.trim().replace(/^.*?([^/\\]+:\d+ › )/, '$1')).sort();
  if (!tests.length) console.log((stdout + stderr).slice(-800));
  return tests;
};
const without = (some, others) => {
  const left = [...others];
  return some.filter((test) => { const at = left.indexOf(test); if (at >= 0) left.splice(at, 1); return at < 0; });
};
console.log(`SHARDS ${recipe.repo}, Playwright ${version}`);
for (const total of [2, 3, 4, 7]) for (let part = 1; part <= total; part++) {
  const shard = `${part}/${total}`;
  const theirs = theirList(shard);
  const said = given.map((one) => {
    const [name, binary] = one.split('=');
    const ours = ourList(binary, shard);
    const [more, less] = [without(ours, theirs), without(theirs, ours)];
    return `${name} ${ours.length}${more.length || less.length ? ` (${more.length} more, ${less.length} missing: ${[...more, ...less][0]})` : ' the same'}`;
  });
  console.log(`SHARDS ${shard}: Playwright ${theirs.length}, ${said.join(', ')}`);
}
