// What `everytest machine` says about a machine before tests run there.
import { test, expect, counting } from './office';

test('says how a machine is and what runs there', async ({ office }) => {
  const before = await office.run(['machine', 'office']);
  expect(before.exitCode, before.stderr).toBe(0);
  expect(before.stdout).toMatch(/Answers in +\d+\.\d ms/);
  expect(before.stdout).toMatch(/Free disk +\d+ [GM]B/);
  expect(before.stdout).toMatch(/Running +nothing/);

  office.write({ 'tests/sums.spec.ts': counting(100, 200) });
  const running = office.run(['check', '--on', 'office', '--no-session']);
  const look = async () => (await office.run(['machine', 'office'])).stdout;
  await expect.poll(look, { timeout: 60_000 }).toMatch(/Running +shop, for \d+ s/);
  expect((await running).exitCode).toBe(0);
  const after = await look();
  expect(after).toMatch(/Running +nothing/);
  // What the machine itself says, in the login shell that tests get there.
  expect(after).toContain((await office.there('"$SHELL" -lc "node --version"')).trim());
});

test('says which machine of a group cannot be used', async ({ office, host }) => {
  office.write({ 'machines.yml': `office:\n  machines:\n    linux: [{ ssh: ${host} }, { ssh: nowhere.invalid }]\n` });
  const { stdout, exitCode } = await office.run(['machine', 'office']);
  expect(exitCode).not.toBe(0);
  expect(stdout).toMatch(/Answers in +\d/);
  expect(stdout).toMatch(/nowhere\.invalid\n +! cannot connect/);
});
