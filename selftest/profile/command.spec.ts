// `everytest profile` reads what a run left, and names the causes that were planted in it.
import { copyFileSync } from 'node:fs';
import { everytest, expect, type Project, test } from '../project';

const SUITE = {
  'everytest.config.ts': 'export default { fullyParallel: true };',
  'a.spec.ts': `import { test as base, expect } from 'everytest';
const test = base.extend<{ account: string }>({
  account: async ({ terminal }, use) => { await terminal.exec(['sleep', '0.3']); await use('ada'); },
});
test('sleeps', async () => { await new Promise((done) => setTimeout(done, 1000)); });
test('signs in', async ({ account }) => { expect(account).toBe('ada'); });
test('signs in again', async ({ account }) => { expect(account).toBe('ada'); });
test('takes long', async ({ terminal }) => { await terminal.exec(['sleep', '2.5']); });
`,
};

const profile = (project: Project, ...given: string[]) => project.run([everytest, 'profile', ...given]);

test('says where the time went', async ({ project }) => {
  project.write(SUITE);
  expect((await project.check('-j2')).exitCode).toBe(0);

  const { stdout, exitCode } = await profile(project, '--json');
  expect(exitCode).toBe(0);
  const told = JSON.parse(stdout);
  expect(told).toMatchObject({ tests: 4, workers: 2 });
  const { app, test: tests, everytest: ours, unexplained } = told.owners;
  expect(Math.abs(app + tests + ours + unexplained - told.tests_ms)).toBeLessThan(0.5);

  const slept = told.phases.find(({ kind }: { kind: string }) => kind === 'sleep').ms;
  expect(slept).toBeGreaterThan(990);
  expect(slept).toBeLessThan(1200);

  const [slowest] = told.slowest_actions;
  expect(slowest).toMatchObject({ place: 'a.spec.ts:8' });
  expect(slowest.ms).toBeGreaterThan(2490);
  expect(slowest.phases[0].kind).toBe('handle');
  expect(told.again_and_again).toContainEqual(expect.objectContaining({ what: 'fixture "account"', times: 2 }));
  expect(told.end.title).toContain('takes long');

  const shown = (await profile(project)).stdout;
  expect(shown).toMatch(/4 tests in .*, 2 workers, busy \d+ %/);
  expect(shown).toMatch(/fixture "account", 2 times/);
  expect(shown).toMatch(/Held up the end: a\.spec\.ts:8 › takes long, alone for the last/);
});

test('says how long the tries took that failed', async ({ project }) => {
  project.write({
    'everytest.config.ts': 'export default {};',
    'a.spec.ts': `import { test, expect } from 'everytest';
test('passes the second time', async ({}, { retry }) => { await new Promise((done) => setTimeout(done, 800)); expect(retry).toBe(1); });
`,
  });
  expect((await project.check('--retries=1')).exitCode).toBe(0);
  const told = JSON.parse((await profile(project, '--json')).stdout);
  expect(told.tried_ms).toBeGreaterThan(790);
  expect(told.tried_ms).toBeLessThan(1200);
  expect(told.before_ms).toBeLessThan(700);
  expect((await profile(project)).stdout).toMatch(/and \d+ms more on tries that failed and were run again|and 1\.\ds more on tries/);
});

test('says what became slower', async ({ project }) => {
  project.write(SUITE);
  expect((await project.check('-j2')).exitCode).toBe(0);
  copyFileSync(project.at('.everytest/last-run.json'), project.at('before.json'));
  project.edit('a.spec.ts', '1000', '1800');
  expect((await project.check('-j2')).exitCode).toBe(0);

  const told = JSON.parse((await profile(project, '--compare', 'before.json', '--json')).stdout);
  expect(told).toMatchObject({ tests: 4, added: 0, removed: 0 });
  expect(told.changed[0].title).toContain('sleeps');
  expect(told.changed[0].phases[0].kind).toBe('sleep');
  expect(told.changed[0].phases[0].ms).toBeGreaterThan(770);
  expect(told.changed[0].phases[0].ms).toBeLessThan(1000);
});

test('writes a trace that viewers open', async ({ project }) => {
  project.write(SUITE);
  expect((await project.check('-j2')).exitCode).toBe(0);
  expect((await profile(project, '--trace', 'trace.json')).exitCode).toBe(0);
  const { traceEvents } = JSON.parse(project.read('trace.json'));
  const bars = traceEvents.filter(({ ph }: { ph: string }) => ph === 'X');
  expect(bars.filter(({ cat }: { cat: string }) => cat === 'test')).toHaveLength(4);
  expect(bars.some(({ name, dur }: { name: string; dur: number }) => name === 'sleep' && dur > 990_000)).toBe(true);
  // Those of a row are next to or inside of each other.
  for (const one of bars) {
    for (const other of bars) {
      if (one === other || one.tid !== other.tid || other.ts < one.ts) continue;
      const isApart = other.ts >= one.ts + one.dur;
      expect(isApart || other.ts + other.dur <= one.ts + one.dur, JSON.stringify([one, other])).toBe(true);
    }
  }
  expect(project.read('trace.json')).not.toContain(project.directory);
});

test('does not leave out an option without a word', async ({ project }) => {
  const { exitCode, stderr } = await profile(project, '--trace', 'trace.json', '--json');
  expect(exitCode).toBe(2);
  expect(stderr).toContain("'--json'");
});

test('says that there is no run', async ({ project }) => {
  const { stderr, exitCode } = await profile(project);
  expect(stderr).toContain('everytest check leaves one');
  expect(exitCode).toBe(1);
});
