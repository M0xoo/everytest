// What is kept of a run on disk, when it does not end as it should or is not the only one.
import { everytest, expect, Project, test } from '../project';
import { spawn } from 'node:child_process';
import { existsSync, readdirSync } from 'node:fs';
import { once } from 'node:events';
import { createServer } from 'node:http';

const WAITS = (title: string, seconds: number) => `import { test } from 'everytest';
test('${title}', async ({ terminal }) => {
  await terminal.exec(['node', '-e', 'console.log(1)']);
  await terminal.exec(['node', '-e', 'setTimeout(() => {}, ${seconds * 1000})']);
});
`;
const KEPT = `import { appendFileSync } from 'node:fs';
import { expect, test } from 'everytest';
test.afterEach(() => appendFileSync('cleaned.txt', 'x'));
test('is kept', async ({ terminal }) => {
  const { stdout } = await terminal.exec(['node', '-e', 'console.log(1)']);
  expect(stdout).toContain('2');
});
`;

const records = (project: Project) => {
  if (!existsSync(project.at('.everytest/runs'))) return [];
  return readdirSync(project.at('.everytest/runs')).filter(name => name !== '.gitignore').sort();
};
/** The events of a record. The last line may be cut off where a run was killed. */
const events = (project: Project, name: string) => {
  const lines = project.read(`.everytest/runs/${name}/events.jsonl`).split('\n');
  return lines.slice(0, -1).map(line => JSON.parse(line));
};
const count = (project: Project, name: string, event: string) => events(project, name).filter(one => one.event === event).length;
const canBeRead = (project: Project) => {
  try {
    return records(project).every(name => events(project, name));
  } catch {
    return false;
  }
};

test('a run that is killed can be read up to there, and does not disturb the next one', async ({ project }) => {
  project.write({
    'a.spec.ts': WAITS('waits', 0).replace("'-e', 'setTimeout(() => {}, 0)'", "'waits.mjs'"),
    'waits.mjs': "import { writeFileSync } from 'node:fs'; writeFileSync('waits', `${process.pid}\\n`); setTimeout(() => {}, 60_000);",
  });
  const env = Object.fromEntries(Object.entries({ ...process.env, ...project.env }).filter(([, value]) => value !== null)) as NodeJS.ProcessEnv;
  const run = spawn(everytest, ['check'], { cwd: project.directory, env, stdio: 'ignore' });
  const ended = once(run, 'exit');
  await expect.poll(() => existsSync(project.at('waits')) && project.read('waits'), { timeout: 30_000 }).toContain('\n');
  const program = Number(project.read('waits'));
  run.kill('SIGKILL');
  await ended;
  // The session that had the run ends with it, and so does what the test started.
  const look = ['node', '-e', `try { process.kill(${program}, 0); console.log('runs'); } catch { console.log('is gone'); }`];
  await expect.poll(async () => (await project.run(look)).stdout, { timeout: 10_000 }).toContain('is gone');
  await expect.poll(() => canBeRead(project), { timeout: 10_000 }).toBe(true);
  const [killed] = records(project);
  const left = events(project, killed);
  expect(left.find(({ event }) => event === 'step_ended')).toMatchObject({ step: 1, error: null });
  expect(left.filter(({ event, passed, status }) => passed || (event === 'ended' && status === 'passed'))).toEqual([]);
  project.write({ 'a.spec.ts': WAITS('waits', 0) });
  expect((await project.run([everytest, 'check'])).exitCode).toBe(0);
  const all = records(project);
  expect(all).toHaveLength(2);
  expect(all[0]).toBe(killed);
  expect(events(project, all[1]).at(-1)).toMatchObject({ event: 'finished', passed: true });
});

test('two runs at once in a folder have a record each', async ({ project }) => {
  project.write({ 'a.spec.ts': WAITS('first', 1), 'b.spec.ts': WAITS('second', 1) });
  const runs = await Promise.all(['a.spec.ts', 'b.spec.ts'].map(file => project.run([everytest, 'check', file])));
  expect(runs.map(({ exitCode }) => exitCode)).toEqual([0, 0]);
  const all = records(project).map(name => events(project, name));
  const titles = all.map(one => one.find(({ event }) => event === 'found').tests.flatMap((test: { titles: string[] }) => test.titles));
  expect(titles.sort()).toEqual([['first'], ['second']]);
  for (const one of all) {
    expect(one.filter(({ event }) => event === 'ended')).toMatchObject([{ status: 'passed' }]);
    expect(one.at(-1)).toMatchObject({ event: 'finished', passed: true });
  }
});

test('a kept test goes on in its record, and what is left of it can be read after the clean-up', async ({ project }) => {
  project.write({ 'a.spec.ts': KEPT });
  const check = [everytest, 'check', '--continue', 'always'];
  expect((await project.run(check)).exitCode).toBe(1);
  const [kept] = records(project);
  expect(events(project, kept).at(-1)).toMatchObject({ event: 'finished', passed: false });
  expect((await project.run(check)).exitCode).toBe(1);
  expect(records(project)).toEqual([kept]);
  expect(count(project, kept, 'finished')).toBe(2);
  // It started over, as it has a terminal, so it was cleaned up once before.
  expect(project.read('cleaned.txt')).toBe('x');
  await project.stop();
  await expect.poll(() => project.read('cleaned.txt')).toBe('xx');
  expect(events(project, kept).filter(({ event }) => event === 'finished')).toHaveLength(2);
  project.edit('a.spec.ts', "'2'", "'1'");
  expect((await project.run(check)).exitCode).toBe(0);
  const all = records(project);
  expect(all).toHaveLength(2);
  expect(events(project, all[1]).at(-1)).toMatchObject({ event: 'finished', passed: true });
});

/** Asks for `/0`, `/1` and so on, one after the other, without an end. */
const ASKS = `import { test } from 'everytest';
test('asks', async ({ request }) => {
  for (let n = 0; ; n++) await request.get(\`\${process.env.ASKED}/\${n}\`);
});
`;

for (const [how, options] of [['in a session', []], ['without a session', ['--no-session']]] as const) {
  test(`what is interrupted ${how} has all steps that ended in its record`, async ({ project }) => {
    test.skip(process.platform === 'win32', 'nobody can press Ctrl-C there for another program');
    project.write({ 'a.spec.ts': ASKS });
    for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP', 'SIGINT', 'SIGINT'] as const) {
      let asked = 0;
      const server = createServer((_, response) => { asked++; response.end('ok'); });
      await once(server.listen(0, '127.0.0.1'), 'listening');
      const env = { ...process.env, ...project.env, ASKED: `http://127.0.0.1:${(server.address() as any).port}` };
      const running = spawn(everytest, ['check', '--record', 'true', ...options], { cwd: project.directory, env: env as any, stdio: 'ignore' });
      const ended = once(running, 'exit');
      await expect.poll(() => asked, { timeout: 20_000 }).toBeGreaterThan(300);
      const before = asked;
      running.kill(signal);
      expect(await ended).toEqual([null, signal]);
      // The answer to the last one may still have been on its way.
      const kept = () => count(project, records(project).at(-1)!, 'step_ended');
      await expect.poll(kept, { timeout: how === 'in a session' ? 5_000 : 1 }).toBeGreaterThanOrEqual(before - 1);
      server.closeAllConnections();
      server.close();
    }
  });
}

test('a run that was told to ignore Ctrl-C goes on', async ({ project }) => {
  test.skip(process.platform === 'win32', 'there are no signals');
  project.write({ 'a.spec.ts': WAITS('waits', 1) });
  const run = `trap '' INT HUP; exec "${everytest}" check --no-session --record true`;
  const running = spawn('sh', ['-c', run], { cwd: project.directory, env: { ...process.env, ...project.env } as any, stdio: 'ignore' });
  const ended = once(running, 'exit');
  await expect.poll(() => records(project).length, { timeout: 20_000 }).toBe(1);
  running.kill('SIGINT');
  running.kill('SIGHUP');
  expect(await ended).toEqual([0, null]);
});

test('a failure has its picture when the page takes a while to draw it', async ({ project }) => {
  project.write({
    'a.spec.ts': `import { test } from 'everytest';
test('fails', async ({ page }) => {
  await page.setContent('<h1>Shop</h1>');
  await page.evaluate(() => {
    setTimeout(() => {
      const end = Date.now() + 2000;
      while (Date.now() < end);
    });
  });
  throw new Error('on purpose');
});
`,
  });
  expect((await project.run([everytest, 'check'])).exitCode).toBe(1);
  const [name] = records(project);
  const pictures = events(project, name).filter(({ event }) => event === 'screen').map(({ shows }) => shows.file);
  expect(pictures).toHaveLength(1);
  expect(existsSync(project.at(`.everytest/runs/${name}/pictures/${pictures[0]}`))).toBe(true);
  expect(events(project, name).find(({ event }) => event === 'ended').annotations).toBeUndefined();
});

test('a failure without a picture says why', async ({ project }) => {
  project.write({
    'a.spec.ts': `import { test } from 'everytest';
test('busy', async ({ page }) => {
  await page.setContent('<h1>Shop</h1>');
  await page.evaluate(() => {
    setTimeout(() => {
      const end = Date.now() + 7000;
      while (Date.now() < end);
    });
  });
  throw new Error('on purpose');
});
`,
    'b.spec.ts': `import { test } from 'everytest';
test('asks', async ({ page }) => {
  page.on('dialog', () => {});
  const asked = page.waitForEvent('dialog');
  await page.setContent('<script>setTimeout(() => confirm("Sure?"))</script>');
  await asked;
  throw new Error('on purpose');
});
`,
  });
  expect((await project.run([everytest, 'check'])).exitCode).toBe(1);
  const all = events(project, records(project)[0]);
  expect(all.filter(({ event }) => event === 'screen')).toEqual([]);
  const notes = all.filter(({ event }) => event === 'ended').flatMap(({ annotations }) => annotations);
  expect(notes.sort((a, b) => a.description.localeCompare(b.description))).toEqual([
    { type: 'no picture', description: 'The page showed a dialog when the test failed, so it was not drawn.' },
    { type: 'no picture', description: 'The screen was not drawn within 5 seconds after the test failed.' },
  ]);
});
