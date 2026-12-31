// usage: node suite.mjs <recipe.json> <rounds> <name=binary|playwright>...: the whole suite of a project, whose server each tool starts itself, in turns
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';

const [recipeFile, rounds, ...given] = process.argv.slice(2);
const recipe = JSON.parse(readFileSync(recipeFile, 'utf8'));
const folder = resolve('project');
mkdirSync(folder, { recursive: true });
const env = { ...process.env, NO_COLOR: '1', FORCE_COLOR: '0', PATH: `${folder}/node_modules/.bin:${process.env.PATH}` };
const run = (command) => {
  if (spawnSync('bash', ['-ec', command], { cwd: folder, env: { ...env, CI: '1' }, stdio: ['ignore', 'inherit', 'inherit'] }).status) throw new Error(`${command} failed`);
};
run(`git init -q . && git fetch -q --depth=1 https://github.com/${recipe.repo} ${recipe.commit} && git checkout -q FETCH_HEAD`);
for (const command of [...recipe.install, 'npx playwright install chromium']) run(command);
delete env.CI;
const report = resolve('report.json');
const all = (suite, titles = []) => [
  ...(suite.specs ?? []).map((spec) => ({ spec, name: [...titles, spec.title].join(' > ') })),
  ...(suite.suites ?? []).flatMap((child) => all(child, [...titles, child.title])),
];
const arms = given.map((one) => ({ name: one.split('=')[0], binary: one.split('=')[1], times: [] }));
const tests = new Map();
for (let round = 0; round < Number(rounds); round++) {
  for (const arm of [...arms.slice(round % arms.length), ...arms.slice(0, round % arms.length)]) {
    spawnSync('bash', ['-c', 'fuser -k 3000/tcp; sleep 1']);
    rmSync(report, { force: true });
    const [command, ...before] = arm.binary === 'playwright' ? ['playwright', 'test'] : [resolve(arm.binary), 'check', '--no-session'];
    const began = Date.now();
    const { stdout, stderr, status } = spawnSync(command, [...before, '--retries=0', '--workers=1', '--reporter=json'], { cwd: folder, encoding: 'utf8', maxBuffer: 1 << 30, timeout: 8 * 60_000, killSignal: 'SIGINT', env: { ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: report } });
    const seconds = (Date.now() - began) / 1000;
    if (!existsSync(report)) {
      console.log(`ROUND ${arm.name} ${round}: no report, ended with ${status}\n${(stdout + stderr).slice(-2000)}`);
      continue;
    }
    const counts = {};
    for (const { spec, name } of all(JSON.parse(readFileSync(report, 'utf8')))) {
      for (const test of spec.tests) {
        const last = test.results.at(-1);
        const verdict = last?.status ?? 'did not run';
        counts[verdict] = (counts[verdict] ?? 0) + 1;
        const seen = tests.get(name) ?? tests.set(name, {}).get(name);
        const mine = (seen[arm.name] ??= {});
        mine[verdict] = (mine[verdict] ?? 0) + 1;
        if (verdict === 'passed' || verdict === 'skipped') continue;
        const said = (last?.errors ?? []).map(({ message }) => message.replace(/\x1b\[\d+m/g, '').replace(/\s+/g, ' ').slice(0, 600)).join(' || ');
        console.log(`WRONG ${arm.name} round ${round} ${name}: ${verdict} ${last?.duration} ms at line ${last?.errors?.map(({ location }) => location?.line).join(',')} ${said}`);
      }
    }
    console.log(`ROUND ${arm.name} ${round}: ${JSON.stringify(counts)} ${seconds.toFixed(1)} s, ended with ${status}`);
  }
}
for (const [name, seen] of tests) console.log(`TEST ${name} ${JSON.stringify(seen)}`);
