// A container of Docker or Podman for each run. What it leaves is asked of Docker, not of EveryTest.
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, symlinkSync } from 'node:fs';
import { join } from 'node:path';
import { everytest, expect, Project, test as base } from '../project';

// A build of a developer needs a glibc as new as that of its computer. Releases are static and need none.
const IMAGE = 'node:24-trixie-slim';

function whyNot() {
  try {
    execFileSync('docker', ['info'], { stdio: 'ignore' });
  } catch {
    return 'there is no Docker on this computer';
  }
}

const reason = whyNot();
if (reason && process.env.CI && process.platform === 'linux') throw new Error(reason);

const docker = (...given: string[]) => execFileSync('docker', given, { encoding: 'utf8' }).split('\n').filter(Boolean);
const left = () => docker('ps', '-a', '--filter', 'name=everytest-', '--format', '{{.Names}}');
const kept = () => docker('image', 'ls', 'everytest-kept', '--format', '{{.Tag}}');

const YML = (more = '') => `sandbox:
  machine: { plugin: container, image: "${IMAGE}"${more} }
  setup:
    run: echo setup >> made.txt
    when: [lock]
  secrets: [SHOP_KEY]
`;
const SPEC = (body: string) => `import { test, expect } from 'everytest';
import { appendFileSync, existsSync, readFileSync } from 'node:fs';
test('looks', async () => {
${body}
});
`;

const test = base.extend<{ nothingStays: void; check: (...given: string[]) => Promise<{ said: string; exitCode: number }> }>({
  project: async ({ project }, use) => {
    project.write({
      'everytest.yml': YML(),
      lock: '1',
      'a.spec.ts': SPEC("  expect(readFileSync('made.txt', 'utf8')).toBe('setup\\n');\n  appendFileSync('made.txt', 'test\\n');"),
    });
    project.env.SHOP_KEY = 'made-for-this-test';
    await use(project);
  },
  check: async ({ project }, use) => {
    await use((...given) => project.run([everytest, 'check', ...given]));
  },
  nothingStays: [
    async ({}, use) => {
      base.skip(!!reason, reason ?? '');
      await use();
      await expect.poll(left, { timeout: 20_000 }).toEqual([]);
    },
    { auto: true },
  ],
});

/** A PATH that has all but these programs. */
function without(project: Project, ...programs: string[]) {
  const folder = project.at('programs');
  mkdirSync(folder);
  const known = new Set(programs);
  for (const from of ['/bin', '/usr/bin', '/usr/sbin'].filter(existsSync)) {
    for (const name of readdirSync(from)) {
      if (!known.has(name)) symlinkSync(join(from, name), join(folder, name));
      known.add(name);
    }
  }
  return folder;
}

test('passes the checks for sandboxes, with Docker', async ({ project }) => {
  const { said, exitCode } = await project.run([everytest, 'plugin', 'check', 'container', `image=${IMAGE}`]);
  expect(said).toContain('✓ goes on from what it kept, and changes do not come back\n');
  expect(said).not.toContain('✗');
  expect(exitCode).toBe(0);
});

test('passes them with Podman', async ({ project }) => {
  test.skip(!existsSync('/usr/bin/podman'), 'there is no Podman on this computer');
  const image = `image=docker.io/library/${IMAGE}`;
  const { said, exitCode } = await project.run([everytest, 'plugin', 'check', 'container', image], { PATH: without(project, 'docker') });
  expect(said).toContain('✓ goes on from what it kept, and changes do not come back\n');
  expect(said).not.toContain('✗');
  expect(exitCode).toBe(0);
  expect(execFileSync('podman', ['ps', '-a', '--filter', 'name=everytest-', '--format', '{{.Names}}'], { encoding: 'utf8' })).toBe('');
});

test('sets up once, later runs go on from there, and only five are kept', async ({ project, check }) => {
  const first = await check();
  expect(first.said).toContain('Sandbox: a container started for this run alone');
  expect(first.said).toContain('Setting up');
  expect(first.said).toContain('1 passed');
  const second = await check();
  expect(second.said).toContain('1 passed');
  expect(second.said).not.toContain('Setting up');
  for (let change = 2; change <= 7; change++) {
    project.write({ lock: String(change) });
    expect((await check()).said).toContain('1 passed');
  }
  expect(kept().length).toBeLessThanOrEqual(5);
  expect((await check()).said).not.toContain('Setting up');
});

test('sees neither the files nor the variables of this computer, and holds its limits', async ({ project, check }) => {
  project.write({
    'everytest.yml': YML(', memory: 1024, processors: 1, processes: 512, network: off'),
    decoy: '',
    'a.spec.ts': SPEC(`  expect(existsSync(${JSON.stringify(project.at('decoy'))})).toBe(false);
  expect(process.env.DECOY_TOKEN).toBeUndefined();
  expect(process.env.SHOP_KEY).toBe('made-for-this-test');
  const limit = (name: string) => readFileSync('/sys/fs/cgroup/' + name, 'utf8').trim();
  expect([limit('memory.max'), limit('pids.max'), limit('cpu.max')]).toEqual([String(1024 ** 3), '512', '100000 100000']);
  expect(await fetch('http://1.1.1.1').then(() => 'reached', () => 'nothing')).toBe('nothing');
  console.log('it is ' + process.env.SHOP_KEY);`),
  });
  project.env.DECOY_TOKEN = 'decoy-key-0815';
  const { said, exitCode } = await check();
  expect(said).toContain('1 passed');
  expect(said).toContain('it is •••');
  expect(said).not.toContain('made-for-this-test');
  expect(exitCode).toBe(0);
});

test('two at once do not see each other', async ({ project, check }) => {
  project.write({
    'a.spec.ts': SPEC(`  appendFileSync('/tmp/visits', 'x');
  await new Promise((resolve) => setTimeout(resolve, 5000));
  expect(readFileSync('/tmp/visits', 'utf8')).toBe('x');`),
  });
  await check();
  const both = Promise.all([check(), check()]);
  await expect.poll(() => left().length, { timeout: 30_000 }).toBe(2);
  for (const { said } of await both) expect(said).toContain('1 passed');
  const runs = project.runs();
  expect(runs).toHaveLength(3);
  for (const { events } of runs) expect(events[0]).toMatchObject({ root: project.directory, place: 'container' });
});

for (const signal of ['SIGINT', 'SIGKILL'] as const) {
  test(`nothing stays when the command gets ${signal}`, async ({ project }) => {
    project.write({ 'a.spec.ts': SPEC("  appendFileSync('/tmp/runs', '');\n  await new Promise((resolve) => setTimeout(resolve, 60_000));") });
    const env = Object.fromEntries(Object.entries({ ...process.env, ...project.env }).filter(([, value]) => value != null));
    const running = spawn(everytest, ['check'], { cwd: project.directory, env: env as any, stdio: 'ignore' });
    const ended = new Promise((resolve) => running.on('exit', resolve));
    await expect.poll(left, { timeout: 60_000 }).toHaveLength(1);
    // The test itself writes this, so it runs by then.
    await expect.poll(() => docker('exec', left()[0], 'sh', '-c', 'ls /tmp'), { timeout: 60_000 }).toContain('runs');
    expect(running.exitCode).toBe(null);
    running.kill(signal);
    await ended;
    await expect.poll(left, { timeout: 20_000 }).toEqual([]);
    // What is there of it can be read.
    for (const { events } of project.runs()) expect(events[0].event).toBe('run');
  });
}

test('says why it cannot start, and runs nothing instead', async ({ project, check }) => {
  project.edit('everytest.yml', IMAGE, 'everytest-has-no-such-image:1');
  const wrong = await check();
  expect(wrong.said).toContain('a container of everytest-has-no-such-image:1 did not start');
  expect(wrong.said).not.toContain('1 passed');
  expect(wrong.exitCode).not.toBe(0);
  const none = await project.run([everytest, 'check'], { PATH: without(project, 'docker', 'podman') });
  expect(none.said).toContain('a container needs Docker or Podman, and neither is installed');
  expect(none.said).not.toContain('1 passed');
});
