// usage: node dev.mjs <recipe.json> <rounds> <name=binary|playwright>...: some files of a project, whose server each tool starts itself, in turns
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';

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
const all = (suite) => [...(suite.specs ?? []), ...(suite.suites ?? []).flatMap(all)];
function once(binary, files) {
  spawnSync('bash', ['-c', 'fuser -k 3000/tcp; sleep 1']);
  rmSync(report, { force: true });
  const [command, ...before] = binary === 'playwright' ? ['playwright', 'test'] : [resolve(binary), 'check', '--no-session'];
  const { stdout, stderr, status } = spawnSync(command, [...before, ...files, '--retries=0', '--workers=1', '--reporter=json'], { cwd: folder, encoding: 'utf8', maxBuffer: 1 << 30, timeout: 5 * 60_000, killSignal: 'SIGINT', env: { ...env, PLAYWRIGHT_JSON_OUTPUT_NAME: report } });
  if (!existsSync(report)) return console.log(`no report, ended with ${status}\n${(stdout + stderr).slice(-2000)}`) ?? [];
  return all(JSON.parse(readFileSync(report, 'utf8'))).flatMap((spec) => spec.tests.map((test) => ({ title: spec.title, last: test.results.at(-1) })));
}
const arms = given.map((one) => ({ name: one.split('=')[0], binary: one.split('=')[1], passed: 0, failed: 0, reasons: {} }));
for (let round = 0; round < Number(rounds); round++) {
  for (const arm of [...arms.slice(round % arms.length), ...arms.slice(0, round % arms.length)]) {
    for (const { title, last } of once(arm.binary, ['2fa', 'note-images', 'onboarding'])) {
      if (last?.status === 'passed') { arm.passed++; continue; }
      if (last?.status === 'skipped') continue;
      arm.failed++;
      const why = `${title.slice(0, 70)}: ${(last?.error?.message ?? last?.status ?? 'did not run').replace(/\x1b\[\d+m/g, '').split('\n').slice(0, 2).join(' | ').slice(0, 200)}`;
      arm.reasons[why] = (arm.reasons[why] ?? 0) + 1;
    }
    console.log(`round ${round} ${arm.name}: ${arm.passed} passed, ${arm.failed} failed so far`);
  }
}
for (const { name, passed, failed, reasons } of arms) console.log(`DEV ${name}: ${passed} passed, ${failed} failed`, JSON.stringify(reasons, null, 1));
copyFileSync('trial/dev/probe.test.ts', join(folder, 'tests/e2e/ours-probe.test.ts'));
for (const { name, binary } of arms) for (const { title, last } of once(binary, ['ours-probe'])) {
  const said = (last?.stdout ?? []).map(({ text }) => text ?? '').join('').split('\n').filter((line) => line.startsWith('PROBE'));
  console.log(`${name} ${title}: ${last?.status} ${said.join('') || last?.error?.message}`);
}
