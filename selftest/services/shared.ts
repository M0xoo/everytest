// What the specs of all services have in common.
import { expect } from '../project';

export const config = (options: string) => `import { defineConfig } from 'everytest';
export default defineConfig({ workers: 4, timeout: 60_000, use: { databaseOptions: { setup: ['schema.sql'], ${options} } } });
`;

export const ALONE = `import { test, expect } from 'everytest';
test.describe.configure({ mode: 'parallel' });
for (let i = 0; i < 24; i++) test('test ' + i, async ({ database }) => {
  await expect(database.table('things')).toHaveRows([{ id: 1, name: 'first' }]);
  await database.insert('things', { name: 'mine' });
  await expect(database.table('things')).toHaveRows([{ id: 1, name: 'first' }, { id: 2, name: 'mine' }]);
});
`;

export const HOLDS = `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
test('holds', async ({ database }) => {
  await expect(database.table('things')).toHaveCount(1);
  writeFileSync('open', '');
  await expect(database.table('things')).toHaveCount(2, { timeout: 50_000 });
});
`;

export async function has(project, program: string) {
  return (await project.run(['sh', '-c', `command -v ${program}`])).exitCode === 0;
}

export async function containers(project) {
  return (await project.run(['docker', 'ps', '-aq', '--filter', 'label=everytest'])).stdout.trim();
}

/** Waits until `there` finds nothing any more. A container that stays tells what it is doing. */
export async function gone(project, there: () => string | Promise<string>, timeout: number) {
  try {
    await expect.poll(there, { timeout }).toBe('');
  } catch (error) {
    const { stdout } = await project.run(['sh', '-c', `for id in $(docker ps -aq --filter label=everytest); do
      docker inspect -f '{{.Name}} {{json .State}}' $id; docker top $id -eo pid,ppid,stat,args; docker logs --tail 12 $id
    done 2>&1; ps -eo pid,ppid,stat,comm | grep -E 'docker|everytest'`]);
    throw new Error(`${error.message}\n\n${stdout}`);
  }
}

/** Kills the plugin of a run in which a test is open. */
export async function killed(project, plugin = 'everytest-database') {
  const run = project.check();
  await expect.poll(() => project.has('open'), { timeout: 60_000 }).toBe(true);
  // A Mac has no /proc, but its ps tells the environment too.
  await project.run(['sh', '-c', `[ -d /proc ] || ps axeww -o pid=,command= | grep -E " XDG_CACHE_HOME=${project.at('cache')}( |$)" |
    awk '$2 ~ /\\/${plugin}$/ { print $1 }' | xargs kill -9
  for p in /proc/[0-9]*; do
    tr '\\0' '\\n' <$p/environ 2>/dev/null | grep -qx "XDG_CACHE_HOME=${project.at('cache')}" && grep -qx ${plugin.slice(0, 15)} $p/comm && kill -9 \${p#/proc/}
  done; true`]);
  return run;
}

/** How many files of a run have this text, those inside of its traces too. */
export async function leaks(project, secret: string) {
  const { stdout } = await project.run(['sh', '-c', `find .everytest test-results -name '*.zip' -exec unzip -oqd unpacked {} \\; 2>/dev/null
    ls unpacked | wc -l; grep -rl --exclude-dir=cache -F "$SECRET" . | wc -l`], { SECRET: secret });
  const [files, count] = stdout.trim().split('\n').map(Number);
  expect(files).toBeGreaterThan(0);
  return count;
}
