// usage: node repeat.mjs <folder of the project> <grep> <rounds> <times> <name=binary|playwright>...
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const [folder, grep, rounds, times, ...given] = process.argv.slice(2);
const arms = given.map((one) => ({ name: one.split('=')[0], binary: one.split('=')[1], passed: 0, failed: 0, other: 0, reasons: {}, seconds: [] }));
const results = resolve('results');
mkdirSync(results, { recursive: true });
const all = (suite) => [...(suite.specs ?? []), ...(suite.suites ?? []).flatMap(all)];
for (let round = 0; round < Number(rounds); round++) {
  // another one goes first each time
  for (const arm of [...arms.slice(round % arms.length), ...arms.slice(0, round % arms.length)]) {
    const [command, ...before] = arm.binary === 'playwright' ? ['npx', 'playwright', 'test'] : [resolve(arm.binary), 'check', '--no-session'];
    const file = `${results}/${arm.name}-${round}.json`;
    rmSync(file, { force: true });
    const args = [...before, '--grep', grep, `--repeat-each=${times}`, '--retries=0', '--workers=1', '--reporter=json'];
    const began = Date.now();
    const { stdout, stderr, status } = spawnSync(command, args, {
      cwd: folder, encoding: 'utf8', maxBuffer: 1 << 30, timeout: 20 * 60_000,
      env: { ...process.env, PATH: `${resolve(folder, 'node_modules/.bin')}:${process.env.PATH}`, CI: '1', NO_COLOR: '1', FORCE_COLOR: '0', PLAYWRIGHT_JSON_OUTPUT_NAME: file },
    });
    arm.seconds.push(Math.round((Date.now() - began) / 1000));
    const steps = `${folder}/.everytest/last-run.json`;
    if (command !== 'npx' && existsSync(steps)) copyFileSync(steps, `${results}/${arm.name}-${round}.steps.json`);
    let report;
    try {
      report = JSON.parse(readFileSync(file, 'utf8'));
    } catch {
      writeFileSync(`${results}/${arm.name}-${round}.txt`, stdout + stderr);
      console.log(`${arm.name} round ${round}: no report, ended with ${status}\n${(stdout + stderr).slice(-2000)}`);
      arm.other += Number(times);
      continue;
    }
    for (const test of all(report).flatMap((spec) => spec.tests)) {
      const last = test.results.at(-1);
      if (last?.status === 'passed') arm.passed++;
      else {
        arm.failed++;
        const why = (last?.error?.message ?? last?.status ?? 'did not run').replace(/\x1b\[\d+m/g, '').split('\n').slice(0, 3).join(' | ').slice(0, 300);
        arm.reasons[why] = (arm.reasons[why] ?? 0) + 1;
      }
    }
    console.log(`round ${round} ${arm.name}: ${arm.passed} passed, ${arm.failed} failed so far, ${arm.seconds.at(-1)} s`);
  }
}
console.log('| | passed | failed | no report | seconds of each round |\n|---|---|---|---|---|');
for (const { name, passed, failed, other, seconds } of arms) console.log(`| ${name} | ${passed} | ${failed} | ${other} | ${seconds.join(', ')} |`);
for (const { name, reasons } of arms) for (const [why, count] of Object.entries(reasons)) console.log(`\n${name}, ${count} times: ${why}`);
