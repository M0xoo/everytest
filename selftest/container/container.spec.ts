// The compose file, as somebody uses it who only has the guide: from nothing to a run on the server, and what is left afterwards.
import { cpSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from 'everytest';

const everytest = process.env.EVERYTEST_UNDER_TEST!;
const image = process.env.SELFTEST_SERVER_IMAGE;
test.skip(!image, 'SELFTEST_SERVER_IMAGE names no image');

const address = 'https://localhost';

test('a server, its owner, a run with a failure, and all of it after a new start', async ({ terminal, request }, info) => {
  const folder = info.outputPath('server');
  mkdirSync(folder, { recursive: true });
  cpSync(join(__dirname, '../../container/compose.yml'), join(folder, 'compose.yml'));
  const env: Record<string, string> = { PATH: process.env.PATH!, HOME: folder, EVERYTEST_IMAGE: image!, SSL_CERT_FILE: join(folder, 'root.crt') };
  const run = async (command: string[], more: Record<string, string> = {}) => {
    const { stdout, stderr, exitCode } = await terminal.exec(command, { cwd: folder, env: { ...env, ...more } });
    return { said: stdout + stderr, exitCode };
  };
  const compose = async (...given: string[]) => {
    const { said, exitCode } = await run(['docker', 'compose', ...given]);
    // For a port that is taken: by whom.
    const sockets = exitCode === 0 ? '' : (await run(['sudo', 'ss', '-tuanp'])).said;
    expect(exitCode, said + sockets).toBe(0);
    return said;
  };
  // The certificate is one that only this proxy knows, as nobody outside can reach the address.
  const ask = async (method: string, path: string, token?: string, data?: object) => {
    const headers = token ? { authorization: `Bearer ${token}` } : {};
    const answer = await request.fetch(`${address}/v1${path}`, { method, headers, ignoreHTTPSErrors: true, ...(data ? { data } : {}) });
    return { status: answer.status(), body: await answer.json().catch(() => undefined) };
  };
  const answers = () => expect.poll(async () => (await ask('GET', '').catch(() => ({ status: 0 }))).status, { timeout: 60_000 }).toBe(200);

  writeFileSync(join(folder, '.env'), 'ADDRESS=localhost\n');
  // Some machines of GitHub have a program of their own at 127.0.0.2:443.
  writeFileSync(join(folder, 'compose.override.yml'), 'services: { proxy: { ports: !override ["127.0.0.1:80:80", "127.0.0.1:443:443"] } }\n');
  try {
    await compose('up', '--detach');
    await answers();
    await compose('cp', 'proxy:/data/caddy/pki/authorities/local/root.crt', 'root.crt');

    const link = (await compose('exec', '-T', 'server', 'everytest', 'server', 'link', '--name', 'ada')).match(/https:\S+\/v1\/owner\/(\S+)/)!;
    const { token } = (await ask('POST', '/owner', undefined, { secret: link[1] })).body;
    expect((await ask('POST', '/accounts', token, { id: 'acme' })).status).toBe(200);
    expect((await ask('POST', '/accounts/acme/projects', token, { id: 'shop' })).status).toBe(200);
    const { key } = (await ask('POST', '/accounts/acme/keys', token, { name: 'ci', project: 'shop' })).body;

    writeFileSync(join(folder, 'shop.spec.ts'), "import { expect, test } from 'everytest';\ntest('adds up', () => expect(1 + 1).toBe(3));\n");
    const checked = await run([everytest, 'check', '--no-session'], { EVERYTEST_SERVER: address, EVERYTEST_KEY: key });
    expect(checked.exitCode, checked.said).toBe(1);
    expect(checked.said).toContain(`${address}/`);
    const runs = async () => (await ask('GET', '/accounts/acme/runs', token)).body?.runs;
    await expect.poll(runs).toMatchObject([{ state: 'failed', tests: 1, failed: 1 }]);
    const before = await runs();

    // As when the computer loses its power, and then with new containers.
    await compose('kill');
    // It can come back before Docker knows that all have ended, and `up` leaves alone what it takes for running.
    await expect.poll(() => compose('ps', '--quiet', '--status', 'running')).toBe('');
    await compose('up', '--detach');
    await answers();
    expect(await runs()).toEqual(before);
    await compose('down');
    await compose('up', '--detach');
    await answers();
    expect(await runs()).toEqual(before);
  } finally {
    await run(['docker', 'compose', 'logs']).then(({ said }) => writeFileSync(info.outputPath('containers.txt'), said));
    await compose('down', '--volumes');
  }
});
