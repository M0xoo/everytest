// Real runs against a copy of the cloud that has just got a new version. deploy.yml starts this in a job that can prove itself.
// CLOUD: its address, CLOUD_VERSION: the version it should have, CLOUD_CLIENT: whom GitHub signs people in for,
// CLOUD_PROJECT: a project there that this repository may send to, EVERYTEST_UNDER_TEST: the command.
import { type ChildProcess, spawn } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test as base, expect } from 'everytest';

const { CLOUD: cloud, CLOUD_VERSION, CLOUD_CLIENT, EVERYTEST_UNDER_TEST, ACTIONS_ID_TOKEN_REQUEST_URL, ACTIONS_ID_TOKEN_REQUEST_TOKEN, CLOUD_PROJECT } =
  process.env as Record<string, string>;

/** Starts the tests of a project with one file on machines of the cloud. */
const test = base.extend<{ begin: (text: string) => { child: ChildProcess; said: () => string; ended: Promise<number | null>; id: () => Promise<string> } }>({
  begin: async ({}, use) => {
    const folder = mkdtempSync('/tmp/cloud-');
    const children: ChildProcess[] = [];
    await use(text => {
      writeFileSync(join(folder, 'one.spec.ts'), text);
      const child = spawn(EVERYTEST_UNDER_TEST, ['check', '--on', 'everytest'], { cwd: folder, env: { ...process.env, EVERYTEST_SERVER: cloud, EVERYTEST_PROJECT: CLOUD_PROJECT } });
      children.push(child);
      let said = '';
      for (const stream of [child.stdout, child.stderr]) stream!.on('data', part => (said += part));
      return {
        child,
        said: () => said,
        ended: new Promise(done => child.on('close', done)),
        async id() {
          await expect.poll(() => said, { timeout: 90_000 }).toMatch(/\/runs\/[\w-]+/);
          return said.match(/\/runs\/([\w-]+)/)![1];
        },
      };
    });
    for (const child of children) child.kill('SIGKILL');
    rmSync(folder, { recursive: true, force: true });
  },
});

/** What the cloud knows of a run, asked by this job. */
async function known(id: string): Promise<{ state: string; why?: string; tests: number; done: number }> {
  const proof = await fetch(`${ACTIONS_ID_TOKEN_REQUEST_URL}&audience=${encodeURIComponent(cloud)}`, { headers: { authorization: `Bearer ${ACTIONS_ID_TOKEN_REQUEST_TOKEN}` } });
  const { value: token } = await proof.json();
  const job = await fetch(`${cloud}/v1/jobs`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ token, project: CLOUD_PROJECT }) });
  const { key } = await job.json();
  return (await fetch(`${cloud}/v1/runs/${id}`, { headers: { authorization: `Bearer ${key}` } })).json();
}

const PAGE = `import { test, expect } from 'everytest';
test('a page', async ({ page }) => {
  await page.goto('https://everytest.dev');
  await expect(page).toHaveTitle(/EveryTest/);
});
`;
const waits = (seconds: number) => `import { test } from 'everytest';
test('waits', async () => {
  test.setTimeout(${seconds + 60}_000);
  await new Promise(done => setTimeout(done, ${seconds}_000));
});
`;

test('it has the new version, and sends people to GitHub', async ({}) => {
  const about = await (await fetch(`${cloud}/v1`)).json();
  expect(about.version).toBe(CLOUD_VERSION);
  const away = await fetch(`${cloud}/v1/sign-in/github`, { redirect: 'manual' });
  const to = new URL(away.headers.get('location')!);
  expect([to.host, to.searchParams.get('client_id')]).toEqual(['github.com', CLOUD_CLIENT]);
  expect(to.searchParams.get('redirect_uri')).toBe(`${cloud}/v1/signed-in/github`);
});

test('a test of a web page passes on a machine', async ({ begin }) => {
  test.setTimeout(240_000);
  const run = begin(PAGE);
  expect(await run.ended, run.said()).toBe(0);
  expect(run.said()).toContain('1 passed');
  // The machine has this version already.
  expect(run.said()).not.toContain('Setting up EveryTest');
  expect(await known(await run.id())).toMatchObject({ state: 'passed', done: 1 });
});

test('a run goes on when the computer that started it is gone', async ({ begin }) => {
  test.setTimeout(240_000);
  const run = begin(waits(40));
  const id = await run.id();
  // A run has a machine a moment before its tests begin there.
  await expect.poll(async () => (await known(id)).tests, { timeout: 90_000, intervals: [2000] }).toBe(1);
  run.child.kill('SIGKILL');
  await expect.poll(async () => (await known(id)).state, { timeout: 120_000, intervals: [3000] }).toBe('passed');
});

// deploy.sh gives a run on the test copy three minutes.
test('a run that takes too long is stopped, and says so', async ({ begin }) => {
  test.setTimeout(480_000);
  const run = begin(waits(400));
  expect(await run.ended).toBe(1);
  expect(await known(await run.id())).toMatchObject({ state: 'stopped', why: expect.stringContaining('one run may take') });
  expect(run.said()).not.toMatch(/\d+ failed/);
});
