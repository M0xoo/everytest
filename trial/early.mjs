// Runs the first tests again and again, and puts what the server, its port and the test did on one line of time.
import { spawn, spawnSync } from 'node:child_process';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';
const [program, rounds] = [process.argv[2], Number(process.argv[3])];
const cwd = 'project';
for (let round = 0; round < rounds; round++) {
  const file = `${process.cwd()}/holders.log`;
  writeFileSync(file, '');
  const watcher = spawn('node', ['holders.mjs', file], { stdio: 'inherit' });
  await sleep(300);
  const began = Date.now();
  const lines = [`${began} everytest starts`];
  const run = spawn(program, ['check', 'tests/e2e/2fa.test.ts', 'tests/e2e/error-boundary.test.ts', '--no-session', '--workers=1', '--retries=0', '--reporter=json'], { cwd, env: { ...process.env, CI: '1' } });
  let all = '';
  for (const out of [run.stdout, run.stderr]) out.on('data', (text) => { all += text; for (const line of String(text).split('\n')) if (/WebServer/.test(line)) lines.push(`${Date.now()} ${line.slice(0, 160)}`); });
  await new Promise((resolve) => run.on('close', resolve));
  lines.push(`${Date.now()} everytest ended`);
  await sleep(100);
  watcher.kill();
  const report = JSON.parse(all.slice(all.indexOf('{\n  "config"'), all.lastIndexOf('\n}') + 2) || '{}');
  const visit = (suite) => { for (const spec of suite.specs ?? []) for (const test of spec.tests) for (const result of test.results) { const start = Date.parse(result.startTime); lines.push(`${start} TEST ${spec.title.slice(0, 30)} ${result.status} ${result.duration} ms ${(result.errors?.[0]?.message ?? '').split('\n')[0].slice(0, 120)}`); } for (const child of suite.suites ?? []) visit(child); };
  for (const suite of report.suites ?? []) visit(suite);
  if (!report.suites) lines.push(`${Date.now()} no report: ${all.slice(-600)}`);
  lines.push(...readFileSync(file, 'utf8').trim().split('\n'));
  console.log(`\nROUND ${round}`);
  for (const line of lines.filter(Boolean).sort((a, b) => parseInt(a) - parseInt(b))) console.log(`${String(parseInt(line) - began).padStart(7)} ${line.replace(/^\d+ /, '')}`);
  await sleep(1000);
}
