// Proof from outside: what a step did is read with the service's own client, and a step that does nothing is noticed.
import { copyFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { everytest, expect } from '../project';

/** Says that `step` is done without doing it. `setup` and `fresh` are options, all others are actions. */
const LAZY = (plugin: string, step: string) => `#!/usr/bin/env node
const { spawn } = require('node:child_process');
const { createInterface } = require('node:readline');
const plugin = spawn(${JSON.stringify(plugin)}, { stdio: ['pipe', 'pipe', 'inherit'] });
const say = (line) => process.stdout.write(line + '\\n');
createInterface({ input: plugin.stdout }).on('line', say);
createInterface({ input: process.stdin }).on('line', (line) => {
  const request = JSON.parse(line);
  if (request.method === 'call' && request.action === '${step}') return say(JSON.stringify({ id: request.id, result: null }));
  if (request.method === 'open') delete request.params.options.${step};
  plugin.stdin.write(JSON.stringify(request) + '\\n');
}).on('close', () => plugin.stdin.end());
plugin.on('exit', (code) => process.exit(code ?? 1));
`;

/** Runs the tests of a project with a plugin that leaves out one kind of step. */
export function checkWithout(project, plugin: string, step: string) {
  project.write({ 'lazy/.keep': '' });
  for (const program of ['everytest', 'everytest-terminal']) copyFileSync(join(dirname(everytest), program), project.at(`lazy/${program}`));
  writeFileSync(project.at(`lazy/${plugin}`), LAZY(join(dirname(everytest), plugin), step), { mode: 0o755 });
  return project.run([project.at('lazy/everytest'), 'check', '--no-session']);
}

/** Steps on a database, which check nothing themselves. The setup leaves a row in `log` before each test. */
export const STEPS = {
  'schema.sql': "INSERT INTO log (said) VALUES ('setup');\n",
  'more.sql': "INSERT INTO things (name, n) VALUES ('four', 3);\nUPDATE things SET n = 4 WHERE name = 'four';\n",
  'a.spec.ts': `import { test } from 'everytest';
test.describe.configure({ mode: 'serial' });
test('adds a row', async ({ database }) => { await database.insert('things', { name: 'one', n: 1 }); });
test('adds rows', async ({ database }) => { await database.insert('things', [{ name: 'two', n: 2 }, { name: 'three', n: null }]); });
test('runs a statement', async ({ database }) => { await database.run("UPDATE things SET n = n + 10 WHERE name = 'one'"); });
test('runs a file', async ({ database }) => { await database.runFile('more.sql'); });
`,
};

/** What is there after the first and the second time: the rows, and how often the setup ran. */
export const ONCE = 'one 11,two 2,three -,four 4 / 4';
export const TWICE = 'one 21,two 2,three -,four 4,one 11,two 2,three -,four 4 / 8';

/** Runs the steps twice, and then without each kind of them, which only somebody outside can see. */
export async function provesSteps(project, plugin: string, steps: string[], { begin, state, once, twice, count }) {
  await begin();
  expect((await project.check()).said).toContain(`${count} passed`);
  expect(await state()).toBe(once);
  expect((await project.check()).said).toContain(`${count} passed`);
  expect(await state()).toBe(twice);
  for (const step of steps) {
    await begin();
    expect((await checkWithout(project, plugin, step)).said, step).toContain(`${count} passed`);
    expect(await state(), step).not.toBe(once);
  }
}
