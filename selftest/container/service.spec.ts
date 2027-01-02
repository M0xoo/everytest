// The plain program as a service of the computer. It adds a user and a service, so it only runs where it is asked to.
import { existsSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { expect, test } from 'everytest';

const everytest = process.env.EVERYTEST_UNDER_TEST!;
test.skip(!process.env.SELFTEST_SERVICE, 'SELFTEST_SERVICE is not set, as this changes the computer');

const address = 'http://localhost:4300';
const setup = ['server', 'setup', '--service', '--name', 'ada', '--address', address];

test('one command makes a service that its owner is signed in to, and that comes back', async ({ terminal, request }) => {
  const run = async (...command: string[]) => {
    const { stdout, stderr, exitCode } = await terminal.exec(command);
    return { said: stdout + stderr, exitCode };
  };
  const works = async (...command: string[]) => {
    const { said, exitCode } = await run(...command);
    expect(exitCode, said).toBe(0);
    return said.trim();
  };
  const status = () => request.get(`${address}/v1`).then(answer => answer.status(), () => 0);

  const user = await run(everytest, ...setup);
  expect(user.said).toContain('put sudo in front');
  const home = await run('sudo', everytest, ...setup);
  expect(home.said).toContain('EVERYTEST_INSTALL=/usr/local');
  await works('sh', '-c', `sudo cp '${dirname(everytest)}'/everytest* /usr/local/bin/`);

  const link = (await works('sudo', 'everytest', ...setup)).match(/http:\S+\/v1\/owner\/(\S+)/)!;
  // It is there as soon as the command is done.
  expect(await status()).toBe(200);
  expect(await works('sudo', 'stat', '-c', '%U %a', '/etc/everytest.env')).toBe('root 600');
  const signedIn = await request.post(`${address}/v1/owner`, { data: { secret: link[1] } });
  expect(signedIn.status()).toBe(200);
  const headers = { authorization: `Bearer ${(await signedIn.json()).token}` };

  expect(await works('systemctl', 'is-enabled', 'everytest')).toBe('enabled');
  const pid = await works('systemctl', 'show', '--property', 'MainPID', '--value', 'everytest');
  expect(await works('ps', '-o', 'user=', '-p', pid)).toBe('everytest');
  expect(await works('sudo', 'stat', '-c', '%U %a', '/var/lib/everytest')).toBe('everytest 700');

  await works('sudo', 'kill', '-9', pid);
  await expect.poll(() => works('systemctl', 'show', '--property', 'MainPID', '--value', 'everytest'), { timeout: 30_000 }).not.toMatch(new RegExp(`^(0|${pid})$`));
  await expect.poll(status, { timeout: 30_000 }).toBe(200);
  expect((await request.get(`${address}/v1/me`, { headers })).status()).toBe(200);

  // The storage is still that of the service after somebody else opened it.
  const again = (await works('sudo', 'everytest', 'server', 'link', '/var/lib/everytest/server.yml')).match(/\/v1\/owner\/(\S+)/)!;
  expect((await request.post(`${address}/v1/owner`, { data: { secret: again[1] } })).status()).toBe(200);

  // Who looks after it names neither its file nor its secrets.
  await works('sudo', 'sh', '-c', `echo 'ACME_SECRET="kept here"' > /etc/everytest.env
    printf 'sign-in:\\n  acme: { plugin: oauth, service: github, client-id: x, client-secret: { secret: ACME_SECRET } }\\n' >> /var/lib/everytest/server.yml`);
  const checked = await run('sudo', 'everytest', 'server', 'check');
  expect(checked.said).toContain('✓ server: listens on');
  expect(checked.said).toContain('sign-in with acme');
  expect(checked.said).not.toContain('is not set');
  // It looks with what the service has, and not with what root may.
  await works('sudo', 'sh', '-c', `printf 'machines: { plugin: containers, image: "nobody-has-this:1" }\\n' >> /var/lib/everytest/server.yml`);
  expect((await run('sudo', 'everytest', 'server', 'check')).said).toMatch(/✗ machines: .*permission denied.*usermod --append --groups docker everytest/s);
  await works('sudo', 'usermod', '--append', '--groups', 'docker', 'everytest');
  expect((await run('sudo', 'everytest', 'server', 'check')).said).toContain('✗ machines: the image nobody-has-this:1 is not on this computer yet');
  expect((await run('everytest', 'server', 'check')).said).toContain('cannot read /var/lib/everytest/server.yml without sudo in front');
  expect(await works('systemctl', 'show', '--property', 'StartLimitIntervalUSec', '--value', 'everytest')).toBe('0');

  // A preview has the name of its commit in what it writes, so that the next one is an update.
  const kept = join(mkdtempSync(join(tmpdir(), 'kept-')), 'monday');
  await works('sudo', 'everytest', 'server', 'backup', '--to', kept);
  expect(JSON.parse(await works('sudo', 'cat', join(kept, 'about.json'))).by).toBe((await works('everytest', '--version')).split(' ')[1]);
  // Restored from any folder, it is the service that gets it.
  await works('sudo', 'systemctl', 'stop', 'everytest');
  expect(await works('sudo', 'everytest', 'server', 'restore', '--from', kept, '--replace')).toContain('brought back');
  expect(await works('sudo', 'stat', '-c', '%U', '/var/lib/everytest/everytest.db')).toBe('everytest');
  expect(existsSync('everytest.db')).toBe(false);
  await works('sudo', 'systemctl', 'start', 'everytest');
  await expect.poll(status, { timeout: 30_000 }).toBe(200);
  expect((await request.get(`${address}/v1/me`, { headers })).status()).toBe(200);

  const twice = await run('sudo', 'everytest', ...setup);
  expect(twice.exitCode).toBe(1);
  expect(twice.said).toContain('is there already');
});
