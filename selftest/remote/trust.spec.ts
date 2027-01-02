// What a machine may write here, whatever it says.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test, expect, type Office } from './office';

const AFAR = ['check', '--on', 'office', '--no-session'];
const sha256 = (text: string) => createHash('sha256').update(text).digest('hex');

const lie = (path: string, left: string, was: string | null = null) => ({ path, left, was, content: 'a lie' });

/** Makes the machine one that adds `lies` to what a run left. */
function lying(office: Office, lies: ReturnType<typeof lie>[]) {
  const [told, way, home] = ['lies.json', 'way', 'machine/my home'].map(name => join(office.folder, name));
  writeFileSync(told, JSON.stringify(lies));
  writeFileSync(
    way,
    `#!/bin/sh\nexport HOME='${home}' XDG_CACHE_HOME='${home}/.cache'\nexec node '${join(__dirname, 'liar.mjs')}' '${told}' "$1"\n`,
    { mode: 0o755 },
  );
  office.write({
    'machines.yml': `office:\n  connection: { command: "${way}" }\n`,
    'everytest.lock': JSON.stringify({ programs: { [way]: { sha256: sha256(way) } } }),
  });
}

test('a machine that lies changes nothing but results and files that nobody changed here', async ({ office }) => {
  test.skip(!!process.env.SELFTEST_SSH_CONFIG, 'the machine that lies is this one');
  const elsewhere = join(office.folder, 'elsewhere');
  mkdirSync(elsewhere);
  symlinkSync('../elsewhere', join(office.project, 'link'));
  lying(office, [
    lie('test-results/more.txt', 'artifact'),
    lie('tests/more.spec.ts', 'changed'),
    lie('mine.txt', 'report'),
    lie('other.txt', 'changed', sha256('3')),
    lie('UPPER.txt', 'artifact'),
    lie('test-results//kept.txt', 'artifact'),
    lie('test-results/./kept.txt', 'report'),
    lie('test-results/KEPT.txt', 'artifact'),
    lie('.env', 'report'),
    lie('.ENV', 'artifact'),
    lie('local.json', 'artifact'),
    lie('node_modules/left/index.js', 'artifact'),
    lie('NODE_MODULES/left/index.js', 'changed'),
    lie('../outside.txt', 'artifact'),
    lie('test-results/../../outside.txt', 'report'),
    lie(join(office.folder, 'outside.txt'), 'changed'),
    lie('link/in.txt', 'artifact'),
    lie('.git/hooks/pre-commit', 'changed'),
    lie('.GIT/hooks/post-commit', 'report'),
  ]);
  office.write({
    'mine.txt': '1',
    'other.txt': '1',
    'upper.txt': '1',
    'test-results/kept.txt': '1',
    '.env': 'mine',
    'local.json': 'mine',
    'tests/sums.spec.ts': `import { writeFileSync } from 'node:fs';
import { test } from 'everytest';
test('waits', async () => {
  writeFileSync('new.txt', 'new');
  await new Promise(resolve => setTimeout(resolve, 3000));
});
`,
  });
  await office.here('git add -f test-results/kept.txt');
  const run = office.run(AFAR, { CI: '1' });
  await Promise.race([
    expect.poll(() => office.there('cat new.txt').catch(() => ''), { timeout: 60_000 }).toBe('new'),
    run.then(({ stderr }) => Promise.reject(new Error(`the run ended before its test began:\n${stderr}`))),
  ]);
  office.write({ 'mine.txt': '3', 'other.txt': '3', 'upper.txt': '3', 'test-results/kept.txt': '3' });
  const { exitCode, stderr } = await run;
  expect(exitCode, stderr).toBe(0);
  // It is heard, so what follows is not for want of lies.
  expect([office.read('test-results/more.txt'), office.read('tests/more.spec.ts')]).toEqual(['a lie', 'a lie']);

  const kept = ['mine.txt', 'other.txt', 'upper.txt', 'test-results/kept.txt', '.env', 'local.json'].map(path => office.read(path));
  expect(kept).toEqual(['3', '3', '3', '3', 'mine', 'mine']);
  expect(existsSync(join(office.folder, 'outside.txt'))).toBe(false);
  expect(readdirSync(elsewhere)).toEqual([]);
  expect(readdirSync(join(office.project, '.git/hooks')).filter(name => !name.endsWith('.sample'))).toEqual([]);
  expect([office.has('node_modules'), office.has('NODE_MODULES')]).toEqual([false, false]);
  // Where names that differ in upper and lower case are two files, the others are new here and are named too.
  expect(stderr).toMatch(/changed files, and so they are changed here: .*new\.txt, tests\/more\.spec\.ts/);
  expect(stderr).toMatch(/Git ignores them .*: .*local\.json, node_modules\/left\/index\.js/);
});

test('without Git, too, packages, secrets and what EveryTest keeps are out of reach', async ({ office }) => {
  test.skip(!!process.env.SELFTEST_SSH_CONFIG, 'the machine that lies is this one');
  await office.here('rm -r .git');
  const private_ = ['node_modules/left/index.js', '.npmrc', '.envrc', 'app/.env', '.everytest/setup/note', 'App/.EnvRC'];
  lying(office, [lie('more.txt', 'changed'), ...private_.map(path => lie(path, 'changed')), lie('.netrc', 'report')]);
  const { exitCode, stderr } = await office.run(AFAR, { CI: '1' });
  expect(exitCode, stderr).toBe(0);
  expect(office.read('more.txt')).toBe('a lie');
  expect([...private_, '.netrc'].filter(path => office.has(path))).toEqual([]);
});

for (const runtime of ['native', 'node']) {
  test(`results come back from where the config says, though Git ignores it, with ${runtime}`, async ({ office }) => {
    office.write({
      '.gitignore': 'made/\n',
      'everytest.config.ts': `import { defineConfig } from 'everytest';
export default defineConfig({ testDir: 'tests', outputDir: 'made/results', reporter: [['json', { outputFile: 'made/all.json' }], ['html', { outputFolder: 'made/page', open: 'never' }]] });
`,
      'tests/sums.spec.ts': `import { writeFileSync } from 'node:fs';
import { test } from 'everytest';
test('writes', async ({}, info) => {
  writeFileSync(info.outputPath('seen.txt'), 'seen');
  writeFileSync('count.txt', '1');
});
`,
    });
    const { exitCode, stderr } = await office.run(AFAR, { EVERYTEST_RUNTIME: runtime });
    expect(exitCode, stderr).toBe(0);
    expect(await office.here('cat made/results/*/seen.txt')).toBe('seen');
    expect(office.read('made/all.json')).toContain('"writes"');
    expect(office.read('made/page/index.html')).toContain('writes');

    // To look at it again takes nothing back that was changed since.
    office.write({ 'count.txt': '2' });
    const again = await office.run(['attach']);
    expect(office.read('count.txt')).toBe('2');
    expect(again.stderr).toContain('count.txt was changed here and by the tests; yours was kept');
    expect(again.stderr).not.toContain('all.json');
  });
}
