// What happens to a run when the connection does not last, or is not made at all.
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { counted, counting, expect, pairs, test, upTo } from './office';

const AFAR = ['check', '--on', 'office'];
const LINES = 60;

/** Starts a run in a terminal, where it can be watched and interrupted. */
async function begin({ terminal, office }: { terminal: any; office: any }, given = AFAR) {
  await terminal.run(['env', '-u', 'CI', ...pairs(office.env), office.everytest, ...given], { cwd: office.project, rows: 200, columns: 160 });
}

test('goes on while the connection breaks again and again', async ({ terminal, office }) => {
  office.write({ 'tests/sums.spec.ts': counting(LINES, 100) });
  await begin({ terminal, office });
  for (const line of [2, 15, 30, 45]) {
    await expect(terminal.getByText(`line ${line}`, { exact: true })).toBeVisible();
    await office.cut();
  }
  await expect(terminal).toHaveExitCode(0);
  const said = await terminal.output();
  expect(counted(said.replaceAll('\r', ''))).toEqual(upTo(LINES));
  expect(said).toContain('The run should go on there');
  expect(said).toContain('1 passed');
});

test('starts once, whenever the connection breaks before', async ({ office }) => {
  office.write({ 'tests/sums.spec.ts': counting(5, 50) });
  await office.run(AFAR);
  // From the first bytes to the first results.
  for (const delay of [100, 200, 300, 450, 600, 900]) {
    const run = office.run(AFAR);
    await new Promise(resolve => setTimeout(resolve, delay));
    await office.cut();
    const { stdout, stderr, exitCode } = await run;
    if (exitCode !== 0) {
      // Before the machine was reached there is nothing to go back to.
      expect(stderr).toContain('cannot connect to box');
      continue;
    }
    expect(counted(stdout)).toEqual(upTo(5));
  }
});

test('notices a connection that says nothing any more', async ({ terminal, office }) => {
  office.write({ 'tests/sums.spec.ts': counting(LINES, 100) });
  await begin({ terminal, office });
  await expect(terminal.getByText('line 5', { exact: true })).toBeVisible();
  await office.cut('STOP');
  await expect(terminal.getByText('nothing came for 15 s')).toBeVisible();
  await expect(terminal).toHaveExitCode(0);
  expect(counted((await terminal.output()).replaceAll('\r', ''))).toEqual(upTo(LINES));
});

test('goes on with a large result where the connection broke', async ({ office }) => {
  office.write({
    'tests/sums.spec.ts': `import { test } from 'everytest';
import { randomBytes } from 'node:crypto';
import { appendFileSync } from 'node:fs';
test('records', ({}, testInfo) => {
  for (let piece = 0; piece < 200; piece++) appendFileSync(testInfo.outputPath('large.bin'), randomBytes(1 << 20));
});
`,
  });
  const results = join(office.project, 'test-results');
  let begun = { size: 0, ino: 0 };
  const arrived = () => {
    const names = existsSync(results) ? readdirSync(results, { recursive: true }).map(String) : [];
    const name = names.find(name => /large\.bin\..*everytest-draft$/.test(name));
    begun = (name && statSync(join(results, name), { throwIfNoEntry: false })) || begun;
    return begun.size;
  };
  const run = office.run(AFAR);
  await expect.poll(arrived, { intervals: [5], timeout: 60_000 }).toBeGreaterThan(8 << 20);
  await office.cut();
  const { stdout, stderr, exitCode } = await run;
  expect(exitCode, stdout + stderr).toBe(0);
  expect(stdout + stderr).toContain('The run should go on there');
  const large = 'find test-results -name "large.bin*" -exec cksum {} +';
  expect(await office.here(large)).toBe(await office.there(large));
  // The file that had begun to arrive is the one that is here now.
  expect(await office.here('ls -i $(find test-results -name large.bin)')).toContain(`${begun.ino} `);
});

test('is picked up after the terminal was closed', async ({ terminal, office }) => {
  office.write({ 'tests/sums.spec.ts': counting(LINES, 100) });
  await begin({ terminal, office });
  await expect(terminal.getByText('line 5', { exact: true })).toBeVisible();
  await terminal.kill('SIGKILL');
  await office.cut();
  await new Promise(resolve => setTimeout(resolve, 1000));
  const during = await office.run(['attach']);
  expect(during.exitCode).toBe(0);
  expect(counted(during.stdout)).toEqual(upTo(LINES));
  // And once more when it is long over.
  const after = await office.run(['attach']);
  expect(counted(after.stdout)).toEqual(upTo(LINES));
  expect(office.has('.everytest/last-run.json')).toBe(true);
});

test('stops over there when it is interrupted here', async ({ terminal, office }) => {
  office.write({ 'tests/sums.spec.ts': counting(300, 100) });
  await begin({ terminal, office });
  await expect(terminal.getByText('line 5', { exact: true })).toBeVisible();
  await terminal.press('Control+c');
  await expect(terminal).toHaveExitCode(130);
  const { stderr, exitCode } = await office.run(['attach']);
  expect(exitCode).toBe(1);
  expect(stderr).toContain('this run was stopped before it was over');
});

for (const kind of ['command', 'plugin']) {
  test(`leaves no program of its ${kind} behind`, async ({ office, host }) => {
    // Found by a number that no other test has.
    const seconds = 100_000 + (process.pid % 100_000) * 10 + (kind === 'plugin' ? 1 : 0);
    office.write({ 'tools/way': `#!/bin/sh\nsleep ${seconds} 2>/dev/null &\nexec ssh -T -o BatchMode=yes ${host} "$1"\n` });
    await office.here('chmod +x tools/way');
    let connection = `command: "${office.project}/tools/way"`;
    if (kind === 'plugin') {
      await office.run(['plugin', 'new', 'connection', 'tools/tunnel.mjs']);
      const way = JSON.stringify(`${office.project}/tools/way`);
      office.write({ 'tools/tunnel.mjs': office.read('tools/tunnel.mjs').replace(`spawn('/bin/sh', ['-c', command])`, `spawn(${way}, [command])`) });
      connection = 'plugin: ./tools/tunnel.mjs';
    }
    office.write({ 'machines.yml': `office:\n  connection: { ${connection} }\n` });
    const name = kind === 'plugin' ? './tools/tunnel.mjs' : `${office.project}/tools/way`;
    const content = kind === 'plugin' ? office.read('tools/tunnel.mjs') : name;
    const sha256 = createHash('sha256').update(content).digest('hex');
    office.write({ 'everytest.lock': JSON.stringify({ programs: { [name]: { sha256 } } }) });
    const { stdout } = await office.run(AFAR, { CI: '1' });
    expect(stdout).toContain('1 passed');
    expect(await office.here(`pgrep -f "[s]leep ${seconds}" || true`)).toBe('');
  });
}

test('has nothing to attach to in a new folder', async ({ office }) => {
  expect((await office.run(['attach'])).stderr).toContain('no run on another machine was started in this folder');
});

test.describe('without a way in', () => {
  const cases = {
    stranger: 'Run `ssh stranger` once and compare the fingerprint',
    locked: 'lets none of your SSH keys in',
    nobody: 'Connection refused',
    // The machine itself is fine; the one on the way to it lets nobody in, or asks something.
    behind: 'the jump host on the way to behind answers, but lets none of your SSH keys in',
    asking: 'does not know the jump host on the way to asking yet',
  };
  for (const [name, words] of Object.entries(cases)) {
    test(`says why: ${name}`, async ({ terminal, office }) => {
      test.skip(!!process.env.SELFTEST_SSH_CONFIG, 'only the machine these tests start has such hosts');
      await begin({ terminal, office }, ['check', '--on', `ssh://${name}`]);
      await expect(terminal).toHaveExitCode(1, { timeout: 15_000 });
      const stderr = (await terminal.output()).replace(/\s+/g, ' ');
      expect(stderr).toContain(`cannot connect to ${name}`);
      expect(stderr).toContain(words);
    });
  }

  test('shows what a command wants while it waits', async ({ terminal, office }) => {
    office.write({
      'machines.yml': 'office:\n  connection: { command: "./tunnel box" }\n',
      tunnel: '#!/bin/sh\necho "To sign in, visit https://login.example.com/a/1" >&2\nuntil [ -f signed-in ]; do sleep 0.1; done\nexec ssh "$@"\n',
    });
    await office.here('chmod +x tunnel');
    await begin({ terminal, office });
    await terminal.submit('y');
    await expect(terminal.getByText('visit https://login.example.com/a/1')).toBeVisible({ timeout: 15_000 });
    await office.here('touch signed-in');
    await expect(terminal).toHaveExitCode(0);
  });

  test('says that a machine never answers', async ({ terminal, office }) => {
    office.write({ 'machines.yml': 'office:\n  connection: { command: "sleep 100; :" }\n' });
    await begin({ terminal, office });
    await expect(terminal.getByText('[y/N]')).toBeVisible();
    await terminal.submit('y');
    await expect(terminal.getByText('office did not answer within 30 s')).toBeVisible({ timeout: 45_000 });
    await expect(terminal).toHaveExitCode(1);
  });
});
