// Tests run in Rust or in Node, and how long something took is written the same way by both.
import { expect, test } from '../project';

const SPEC = `import { test } from 'everytest';
import { setTimeout } from 'node:timers/promises';

test('takes its time', async () => {
  console.time('build');
  console.time('build');
  await setTimeout(1050);
  console.timeLog('build', 'half', { done: 1 });
  console.timeEnd('build');
  console.timeEnd('build');
  console.time();
  console.timeLog();
  console.timeEnd();
});`;

test('console.time writes in Rust what it writes in Node', async ({ project }) => {
  project.write({ 'a.spec.ts': SPEC });
  const written = async (runtime: string) => {
    project.env.EVERYTEST_RUNTIME = runtime;
    const { said, exitCode } = await project.check();
    expect(exitCode, said).toBe(0);
    const lines = said.split('\n').map((line) => line.trim().replace(/\(node:\d+\)/, '(node)').replace(/\d+(\.\d+)?(m?s)\b/, '0$2'));
    return lines.filter((line) => /^(build|default): |Warning: /.test(line)).sort();
  };
  const node = await written('node');
  expect(node).toEqual([
    "(node) Warning: Label 'build' already exists for console.time()",
    "(node) Warning: No such label 'build' for console.timeEnd()",
    'build: 0s',
    'build: 0s half { done: 1 }',
    'default: 0ms',
    'default: 0ms',
  ]);
  expect(await written('native')).toEqual(node);
});
