// A command and a server that are not of the same version. The other side is a stand-in here.
import { createServer } from 'node:http';
import { mkdirSync, writeFileSync } from 'node:fs';
import type { AddressInfo } from 'node:net';
import { join } from 'node:path';
import { expect, test } from './team';

const everytest = process.env.EVERYTEST_UNDER_TEST!;

test('a server refuses a command that is too old, and says what to do', async ({ server, request }) => {
  const ask = (path: string, agent: string) => request.get(server.address + path, { headers: { 'user-agent': agent } });
  const refused = await ask('/v1/me', 'everytest/0.0.0');
  expect(refused.status()).toBe(426);
  expect((await refused.json()).error).toMatch(/^it needs EveryTest \S+ or newer, and this one is 0\.0\.0\. https:/);
  // Whoever is refused can still ask what the server takes.
  const about = await ask('/v1', 'everytest/0.0.0');
  expect(about.headers()['everytest-version']).toBe((await about.json()).version);
  expect((await about.json()).oldest).toMatch(/^\d+\.\d+\.\d+$/);
  for (const agent of ['everytest/99.0.0', 'Mozilla/5.0']) expect((await ask('/v1/me', agent)).status()).toBe(401);
});

for (const [what, version, status, error, code, said] of [
  ['too old', '9.0.0', 426, 'it needs EveryTest 8.0.0 or newer', 1, /it needs EveryTest 8\.0\.0 or newer/],
  ['a bit old', '9.0.0', 200, undefined, 0, /has EveryTest 9\.0\.0 already, and this one is \d/],
  ['newer than the server', '0.0.0', 404, 'there is no POST /v1/runs', 1, /there is no POST \/v1\/runs\. It has EveryTest 0\.0\.0, which may not know this yet/],
] as const)
  test(`a command that is ${what} says so before anything starts`, async ({ terminal }, info) => {
    const agents = new Set<string>();
    const asked: string[] = [];
    const service = createServer((request, response) => {
      agents.add(request.headers['user-agent']!);
      asked.push(`${request.method} ${request.url}`);
      request.resume();
      const run = { id: 'r', state: 'passed', lines: 0, page: '/runs/r' };
      response.writeHead(status, { 'everytest-version': version }).end(JSON.stringify(error ? { error } : run));
    });
    await new Promise<void>(resolve => service.listen(0, '127.0.0.1', resolve));
    const { port } = service.address() as AddressInfo;
    const folder = info.outputPath('shop');
    mkdirSync(folder, { recursive: true });
    writeFileSync(join(folder, 'a.spec.ts'), "import { test } from 'everytest';\ntest('a', () => {});\n");
    const env = { HOME: folder, XDG_CONFIG_HOME: join(folder, '.config'), EVERYTEST_SERVER: `http://127.0.0.1:${port}`, EVERYTEST_KEY: 'none', CI: '1', NO_COLOR: '1' };
    const way = error ? ['check', '--on', 'everytest'] : ['show', `http://127.0.0.1:${port}/runs/r`];
    const { exitCode, stdout, stderr } = await terminal.exec([everytest, ...way], { cwd: folder, env });
    service.close();
    expect(stderr).toMatch(said);
    expect(exitCode, stdout + stderr).toBe(code);
    expect(stderr.match(/EveryTest 9\.0\.0 already/g)?.length ?? 0).toBe(error ? 0 : 1);
    expect([...agents]).toEqual([expect.stringMatching(/^everytest\/\d+\.\d+\.\d+/)]);
    if (error) expect(asked).toHaveLength(1);
  });

test('show says when something else answers at the address', async ({ terminal }) => {
  // As a proxy does for a name that it does not know.
  const proxy = createServer((_, response) => response.end());
  await new Promise<void>(resolve => proxy.listen(0, '127.0.0.1', resolve));
  const address = `http://127.0.0.1:${(proxy.address() as AddressInfo).port}`;
  const { exitCode, stderr } = await terminal.exec([everytest, 'show', `${address}/runs/r`], { env: { EVERYTEST_SERVER: address, EVERYTEST_KEY: 'none' } });
  proxy.close();
  expect(exitCode).toBe(1);
  expect(stderr).toContain(`${address} does not answer like a server of EveryTest`);
});
