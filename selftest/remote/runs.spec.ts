// What a run on another machine gives, next to the same run here.
import { spawn } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { counting, expect, test, type Office } from './office';

const AFAR = ['check', '--on', 'office'];

/** What people read, without how long it took and what only one side has to say. */
const essence = (said: string) =>
  said
    .replace(/^ {2}Setting up EveryTest.*\n/gm, '')
    .replace('everytest check --on office', 'everytest check')
    .replace(/\d+(\.\d+)?\s?m?s\b/g, 'TIME')
    .replace(/ +/g, ' ');

test('passes with the same output', async ({ office }) => {
  const there = await office.run(AFAR);
  const here = await office.run(['check', '--no-session']);
  expect(there.exitCode).toBe(0);
  expect(essence(there.stdout + there.stderr)).toBe(essence(here.stdout + here.stderr));
  expect(there.stdout).toContain('1 passed');
});

test('fails with the same output and files', async ({ office }) => {
  office.write({
    'tests/fails.spec.ts': `import { writeFileSync } from 'node:fs';
import { test, expect } from 'everytest';
test('fails', async ({}, info) => {
  writeFileSync(info.outputPath('note.txt'), 'left here');
  expect({ total: 1 }).toEqual({ total: 2 });
});
`,
  });
  // One worker, or the two files end in any order.
  const how = ['--workers=1', '--reporter=list,json'];
  const here = await office.run(['check', '--no-session', ...how], { PLAYWRIGHT_JSON_OUTPUT_NAME: 'here.json' });
  await office.here('mv test-results here-results');
  const there = await office.run([...AFAR, ...how], { PLAYWRIGHT_JSON_OUTPUT_NAME: 'there.json' });
  expect(there.exitCode).toBe(1);
  expect(essence(there.stdout)).toBe(essence(here.stdout));
  expect(there.stdout).toContain('Run it again: everytest check --on office tests/fails.spec.ts:3');
  const files = async (folder: string) => (await office.here(`cd ${folder} && find . -type f | sort`)).trim();
  expect(await files('test-results')).toBe(await files('here-results'));
  expect(await office.here('cat test-results/*/note.txt')).toBe('left here');
  // Reports name files where they are here.
  expect(office.read('there.json')).toContain(office.project);
  expect(office.read('there.json')).not.toContain('/everytest/');
  expect(JSON.parse(office.read('.everytest/last-run.json')).tests).toHaveLength(2);
});

test('sends only what changed, and removes what is gone', async ({ office }) => {
  office.write({ 'data/a.txt': 'a', 'data/b.txt': 'b', 'data/deep/c.txt': 'c' });
  await office.run(AFAR);
  const inodes = async () => Object.fromEntries((await office.there('ls -i data/*.txt')).trim().split('\n').map(line => line.trim().split(/ +/).reverse()));
  const before = await inodes();
  office.write({ 'data/a.txt': 'changed' });
  await office.here('rm -r data/deep');
  // What a run leaves over there is not ours to delete.
  await office.there('mkdir -p node_modules/x && echo 1 > node_modules/x/index.js');
  expect((await office.run(AFAR)).exitCode).toBe(0);
  const after = await inodes();
  expect(after['data/b.txt']).toBe(before['data/b.txt']);
  expect(after['data/a.txt']).not.toBe(before['data/a.txt']);
  expect(await office.there('cat data/a.txt; ls data; ls node_modules')).toBe('changeda.txt\nb.txt\nx\n');
});

test('keeps secrets and ignored files here, and says so when a test asks for one', async ({ office }) => {
  office.write({
    '.env': 'TOKEN=1',
    'local.json': '{}',
    'tls/server.key': 'secret',
    'tests/reads.spec.ts': `import { readFileSync } from 'node:fs';
import { test, expect } from 'everytest';
test('reads', () => {
  expect(process.env.SHOP_TOKEN).toBeUndefined();
  readFileSync('local.json');
});
`,
  });
  const { stdout, stderr, exitCode } = await office.run(AFAR, { SHOP_TOKEN: 'x-y-z' });
  expect(exitCode).toBe(1);
  expect(await office.there('ls -a; ls tls 2>/dev/null || true')).not.toMatch(/^(\.env|local\.json|server\.key)$/m);
  // Nor can others who use the machine read what did go there.
  expect(await office.there('ls -ld ..')).toMatch(/^drwx------/);
  expect(stderr).toMatch(/local\.json stays on this computer, as Git ignores it\. If tests need it, copy it to .*shop on box/);
  expect(stderr).toMatch(/Not sent, as they look like secrets and are not in Git: tls\/server\.key\. If tests need one, copy it to .*shop on box/);
  expect(stderr).toContain('the project reads it: SHOP_TOKEN');
  expect(stdout + stderr).not.toContain('x-y-z');
});

test('brings back what tests change, unless it was changed here too', async ({ office }) => {
  office.write({
    'count.txt': '1',
    'mine.txt': '1',
    'tests/writes.spec.ts': `import { writeFileSync } from 'node:fs';
import { test } from 'everytest';
test('writes', async () => {
  writeFileSync('new.txt', 'new');
  writeFileSync('count.txt', '2');
  writeFileSync('mine.txt', '2');
  console.log('written');
  await new Promise(resolve => setTimeout(resolve, 3000));
});
`,
  });
  const run = office.run(AFAR);
  await expect.poll(() => office.there('cat mine.txt').catch(() => ''), { timeout: 60_000 }).toBe('2');
  office.write({ 'mine.txt': '3' });
  const { exitCode, stderr } = await run;
  expect(exitCode).toBe(0);
  expect([office.read('new.txt'), office.read('count.txt'), office.read('mine.txt')]).toEqual(['new', '2', '3']);
  expect(stderr).toContain('mine.txt was changed here and by the tests; yours was kept');
});

test('sees a variable that was set there after the last run', async ({ office }) => {
  office.write({ 'tests/sums.spec.ts': `import { test } from 'everytest';\ntest('looks', () => console.log('it is ' + process.env.OFFICE_COLOUR));\n` });
  expect((await office.run(AFAR)).stdout).toContain('it is undefined');
  // Which of them counts depends on the shell of the user.
  const profiles = ['.zprofile', '.bash_profile', '.profile'].map(name => `~/${name}`);
  await office.there(`for file in ${profiles.join(' ')}; do echo "export OFFICE_COLOUR=green" >> "$file"; done`);
  expect((await office.run(AFAR)).stdout).toContain('it is green');
  await office.there(`for file in ${profiles.join(' ')}; do sed "/OFFICE_COLOUR/d" "$file" > ~/kept; mv ~/kept "$file"; done`);
});

test('has one folder there for all jobs of a repository in CI', async ({ office }) => {
  const job = async (name: string) => {
    await office.here(`git remote remove origin; git remote add origin https://${name}@git.example/team/shop.git`);
    // An empty computer, as in every job.
    const { exitCode } = await office.run(AFAR, { CI: '1', XDG_CACHE_HOME: `${office.folder}/${name}` });
    expect(exitCode).toBe(0);
  };
  await job('one');
  await office.there('mkdir -p node_modules && echo kept > node_modules/kept');
  await job('two');
  expect((await office.there('cat node_modules/kept; ls -d ~/everytest/*/shop | wc -l')).split(/\s+/)).toEqual(['kept', '1', '']);
});

test('removes there what tests made and what is deleted here since', async ({ office }) => {
  const spec = (word: string) => `import { appendFileSync } from 'node:fs';
import { expect, test } from 'everytest';
test('adds', () => {
  appendFileSync('count.txt', 'once ');
  appendFileSync('kept.log', 'once ');
});
test('compares', () => expect('${word}').toMatchSnapshot('word.txt'));
`;
  const words = 'tests/makes.spec.ts-snapshots';
  office.write({ '.gitignore': `${office.has('.gitignore') ? office.read('.gitignore') : ''}\nkept.log\n`, 'tests/makes.spec.ts': spec('old') });
  await office.run(AFAR);
  expect(office.read('count.txt')).toBe('once ');
  expect(await office.here(`cat ${words}/*`)).toBe('old');
  await office.here(`rm -r count.txt ${words}`);
  office.write({ 'tests/makes.spec.ts': spec('new') });
  await office.run(AFAR);
  expect(office.read('count.txt')).toBe('once ');
  expect(await office.here(`cat ${words}/*`)).toBe('new');
  // It never came here, so nobody deleted it.
  expect(await office.there('cat kept.log')).toBe('once once ');
});

for (const runtime of ['native', 'node']) {
  test(`fails when a test stays here that the config runs, though Git ignores it, with ${runtime}`, async ({ office }) => {
    const config = (more: string) => `import { defineConfig } from 'everytest';\nexport default defineConfig({ testDir: 'tests'${more} });\n`;
    office.write({
      'tests/.gitignore': 'built/\n',
      'tests/built/made.spec.ts': office.read('tests/sums.spec.ts'),
      'tests/built/helper.ts': '',
      'everytest.config.ts': config(', respectGitIgnore: true'),
    });
    const env = { EVERYTEST_RUNTIME: runtime };
    const left = await office.run(AFAR, env);
    expect(left.exitCode, left.stderr).toBe(0);
    expect(left.stderr).not.toContain('made.spec.ts');

    office.write({ 'everytest.config.ts': config('') });
    const { stderr, exitCode } = await office.run(AFAR, env);
    expect(exitCode).toBe(1);
    expect(stderr).toContain('tests/built/made.spec.ts');
    expect(stderr).toContain('Git ignores this file, so it stayed on your computer');
    expect(stderr).not.toContain('helper.ts');
    // A run of something else does not need it.
    expect((await office.run([...AFAR, 'sums'], env)).exitCode).toBe(0);

    await office.here('git add -f tests/built/made.spec.ts');
    const sent = await office.run(AFAR, env);
    expect(sent.exitCode, sent.stderr).toBe(0);
    expect(sent.stdout).toContain('made.spec.ts');
  });
}

test('runs there for an agent that names the machine', async ({ office }) => {
  office.write({
    'data/a.txt': 'a',
    'tests/where.spec.ts': `import { readFileSync, writeFileSync } from 'node:fs';\nimport { test } from 'everytest';
test('writes', () => writeFileSync('data/a.txt', 'from ' + process.cwd()));\ntest('fails', () => { readFileSync('local.json'); });\n`,
    'local.json': '{}',
  });
  await office.here('git add -A');
  const ask = async (on: string) => {
    const call = { name: 'run_tests', arguments: { on } };
    const hello = { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'check', version: '1' } };
    const messages = [{ id: 1, method: 'initialize', params: hello }, { method: 'notifications/initialized' }, { id: 2, method: 'tools/call', params: call }];
    const input = messages.map(message => `${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`).join('');
    const { CI, ...env } = process.env;
    const server = spawn(office.everytest, ['mcp'], { cwd: office.project, env: { ...env, ...office.env }, stdio: ['pipe', 'pipe', 'inherit'] });
    server.stdin.write(input);
    // It gives up what it is asked 5 s after its input has ended.
    for await (const line of createInterface({ input: server.stdout })) {
      const { id, result } = JSON.parse(line);
      if (id !== 2) continue;
      server.stdin.end();
      return { text: result.content[0].text, isError: result.isError ?? false };
    }
    throw new Error('the server ended without an answer');
  };
  const { text, isError } = await ask('office');
  expect(isError, text).toBe(false);
  expect(text).toMatch(/where\.spec\.ts:4[^]*1 failed[^]*2 passed/);
  // What the command line says beside the run is for the agent too.
  expect(text).toContain('local.json stays on this computer, as Git ignores it');
  expect(office.read('data/a.txt')).toBe(`from ${(await office.there('pwd -P')).trim()}`);
  const unknown = await ask('nowhere');
  expect(unknown.isError).toBe(true);
  expect(unknown.text).toContain('nowhere');
});

test('says what is wrong in a test file', async ({ office }) => {
  office.write({ 'tests/broken.spec.ts': `import { test } from 'everytest';\ntest('broken', () => {\n  const = 1;\n});\n` });
  const here = await office.run(['check', '--no-session']);
  const there = await office.run(AFAR);
  expect(there.exitCode).toBe(1);
  expect(essence(there.stderr)).toBe(essence(here.stderr));
  expect(there.stderr).toContain('broken.spec.ts');
});

test('carries on where a test stopped', async ({ office }) => {
  const steps = (last: string) => `import { test, expect } from 'everytest';
test('takes steps', async ({ terminal }) => {
  const { stdout } = await terminal.exec('sleep 2; echo done');
  expect(stdout).toBe('done\\n');
  expect(1).toBe(${last});
});
`;
  office.write({ 'tests/sums.spec.ts': steps('2') });
  expect((await office.run(AFAR)).exitCode).toBe(1);
  // A file that Git ignores, as tests leave them, changes nothing.
  office.write({ 'tests/sums.spec.ts': steps('1'), 'test-results/left.ts': '' });
  const { stdout, exitCode } = await office.run(AFAR);
  expect(stdout).toContain('Carried on from where the test stopped');
  expect(exitCode).toBe(0);
  const all = `${office.project}/.everytest/runs`;
  const [name, ...others] = readdirSync(all).filter((name) => name !== '.gitignore');
  expect(others).toEqual([]);
  const run = JSON.parse(readFileSync(`${all}/${name}/events.jsonl`, 'utf8').split('\n')[0]);
  expect(run).toMatchObject({ event: 'run', root: realpathSync(office.project), on: 'office' });
  expect(run.place).toBeUndefined();
});

test('knows what failed last and what changed, without Git over there', async ({ office }) => {
  office.write({ 'tests/fails.spec.ts': `import { test, expect } from 'everytest';\ntest('fails', () => {\n  expect(1).toBe(2);\n});\n` });
  // It failed here, and is tried again there.
  await office.run(['check', '--no-session']);
  for (const which of ['--last-failed', '--only-changed']) {
    const { stdout } = await office.run([...AFAR, which]);
    expect(stdout).toContain('1 failed');
    expect(stdout).not.toContain('passed');
  }
});

test('says when the machine has no browser', async ({ office }) => {
  office.write({ 'tests/page.spec.ts': `import { test } from 'everytest';\ntest('page', async ({ page }) => {\n  await page.goto('about:blank');\n});\n` });
  // As if there was none, wherever this runs.
  await office.here(`sed -i.bak 's/^import/process.env.HOME = "\\/nowhere";\\nimport/' tests/page.spec.ts`);
  const { stdout, stderr, exitCode } = await office.run([...AFAR, 'page']);
  test.skip(exitCode === 0, 'this machine has one that is installed for everybody');
  expect(stdout + stderr).toContain('there is no browser yet');
});

test('leaves an older EveryTest on the machine alone', async ({ office }) => {
  await office.there('true').catch(() => '');
  const ssh = `"${office.folder}/bin/ssh" box`;
  await office.here(
    `${ssh} 'b=~/.cache/everytest/builds/0123456789abcdef; mkdir -p "$b"; printf "#!/bin/sh\\necho old\\n" > "$b/everytest"; chmod +x "$b/everytest"'`,
  );
  const { exitCode, stderr } = await office.run(AFAR);
  expect(exitCode).toBe(0);
  expect(stderr).toContain('Setting up EveryTest on box');
  expect((await office.run(AFAR)).stderr).not.toContain('Setting up');
  expect(await office.here(`${ssh} '~/.cache/everytest/builds/0123456789abcdef/everytest'`)).toBe('old\n');
});

test('waits for a run that already uses the files', async ({ office }) => {
  office.write({ 'tests/sums.spec.ts': counting(20, 200) });
  const first = office.run(AFAR);
  await expect.poll(() => office.there('ls ../runs').catch(() => ''), { timeout: 60_000 }).toContain('.log');
  const second = await office.run(AFAR);
  expect(second.stderr).toContain('Waiting for another run of this project on box');
  expect([second.exitCode, (await first).exitCode]).toEqual([0, 0]);
});

test.describe('machines.yml', () => {
  test('is asked for when there is none', async ({ office }) => {
    await office.here('rm machines.yml');
    const { stderr, exitCode } = await office.run(AFAR);
    expect(exitCode).toBe(1);
    expect(stderr).toContain('there is no machines.yml here');
    expect((await office.run(['check', '--on', 'ssh://box'])).exitCode).toBe(0);
  });

  test('says what it has', async ({ office }) => {
    expect((await office.run(['check', '--on', 'ofice'])).stderr).toContain('has no "ofice"; it has office');
  });

  test('can list machines, of which the first that answers is taken', async ({ office }) => {
    office.write({ 'machines.yml': 'office:\n  machines:\n    linux: [{ ssh: "127.0.0.1:1" }, { ssh: box }]\n' });
    const { stderr, exitCode } = await office.run(AFAR);
    expect(exitCode).toBe(0);
    expect(stderr).toContain('cannot connect to 127.0.0.1:1');
    expect(stderr).toContain('Running on box');
  });
});

test('names a file that nobody can read, and sends nothing', async ({ office }) => {
  office.write({ 'data/locked.txt': '1' });
  await office.here('chmod 000 data/locked.txt');
  const { stderr, exitCode } = await office.run(AFAR);
  expect(exitCode).toBe(1);
  expect(stderr).toContain('cannot read data/locked.txt on this computer, so nothing was sent');
});

test('names the variables a test reads, and no file it never asked for', async ({ office }) => {
  office.write({
    '.env': 'SHOP=1',
    'tests/reads.spec.ts': `import { test, expect } from 'everytest';\ntest('reads', () => {\n  const { SHOP_URL } = process.env;\n  expect(SHOP_URL ?? process.env['SHOP_KEY']).toBe('x');\n});\n`,
  });
  const { stderr } = await office.run(AFAR, { SHOP_URL: 'x', SHOP_KEY: 'x' });
  expect(stderr).toContain('the project reads it: SHOP_KEY, SHOP_URL');
  expect(stderr).not.toContain('.env stays');
});

test('keeps its own files apart from those of a project called like them', async ({ office }) => {
  for (const name of ['runs', 'used']) {
    await office.here(`cp -R . ../${name}`);
    const { stdout, exitCode } = await office.runIn(join(office.folder, name), AFAR);
    expect(stdout).toContain('1 passed');
    expect(exitCode).toBe(0);
    expect(await office.here(`git -C ../${name} status --short`)).toBe('');
  }
});

test.describe('a machine', () => {
  test.skip(!!process.env.SELFTEST_SSH_CONFIG, 'only the machine these tests start is ours to change');
  const home = (office: Office) => join(office.folder, 'machine', 'my home');

  test('may print something at login that has no end of a line', async ({ office }) => {
    for (const file of ['.zprofile', '.profile']) writeFileSync(join(home(office), file), `printf '\\033]0;box\\007Loading... '\n`);
    expect((await office.run(AFAR)).exitCode).toBe(0);
  });

  for (const isNamed of [false, true]) {
    test(isNamed ? 'may name another Node than its own' : 'may have a Node that is too old', async ({ office }) => {
      const old = join(office.folder, 'old');
      mkdirSync(old);
      const node = (await office.here('node -p process.execPath')).trim();
      writeFileSync(join(old, 'node'), '#!/bin/sh\n[ "$1" = --version ] && echo v18.19.1 && exit\necho "node: bad option: $1" >&2\nexit 9\n', { mode: 0o755 });
      const login = `export PATH='${old}':"$PATH" EVERYTEST_NODE='${isNamed ? node : ''}'\n`;
      for (const file of ['.zprofile', '.profile']) writeFileSync(join(home(office), file), login);
      const { exitCode, stderr } = await office.run(AFAR, { EVERYTEST_RUNTIME: 'node', EVERYTEST_NODE: node });
      expect(exitCode, stderr).toBe(isNamed ? 0 : 1);
      if (isNamed) return;
      expect(stderr).toContain('`node` is 18.19.1');
      expect(stderr).toContain('That is Node on box. EVERYTEST_NODE is not sent: set it there, in the profile of the login shell');
    });
  }

  test('may have a shell that takes no -lc', async ({ office }) => {
    const shell = join(office.folder, 'tcsh');
    writeFileSync(shell, '#!/bin/sh\n[ "$1" = -c ] || { echo "Unknown option: $1" >&2; exit 1; }\nexec sh -c "$2"\n', { mode: 0o755 });
    await office.here(`sed -i.bak 's#^SetEnv#SetEnv "SHELL=${shell}"#' ../machine/sshd_config && kill -HUP $(cat ../machine/pid) && sleep 1`);
    expect((await office.run(AFAR)).exitCode).toBe(0);
  });

  test('that lets nobody write is no machine that is away', async ({ office }) => {
    await office.here(`mkdir -p "${home(office)}/.cache/everytest" && chmod 555 "${home(office)}/.cache/everytest"`);
    const { stderr, exitCode } = await office.run(AFAR);
    await office.here(`chmod 755 "${home(office)}/.cache/everytest"`);
    expect(exitCode).toBe(1);
    expect(stderr).toContain('box answers, but EveryTest cannot be set up there');
    expect(stderr).not.toContain('broken pipe');
  });
});
