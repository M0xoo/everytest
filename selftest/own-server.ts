// A server that somebody sets up for the tests of a team, with nothing but the command.
import { appendFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { ended, started } from './server/team';

export interface OwnServer {
  ask(method: string, path: string, data?: object): Promise<{ status: number; body: any }>;
  /** What CI gets, to run the project `shop`. */
  key: string;
  end(): Promise<void>;
}

/** Sets one up in `folder`. Others reach it at `address`; `yaml` is what `server.yml` gets besides. */
export async function setUp(
  terminal: any,
  { everytest, folder, address, listen, yaml, env }: { everytest: string; folder: string; address: string; listen: string; yaml: string; env: Record<string, string> },
): Promise<OwnServer> {
  mkdirSync(folder, { recursive: true });
  const setup = [everytest, 'server', 'setup', '--address', address, '--listen', listen, '--name', 'ada'];
  const { stdout, stderr, exitCode } = await terminal.exec(setup, { cwd: folder, env });
  if (exitCode !== 0) throw new Error(stdout + stderr);
  const [, secret] = stdout.match(/\/v1\/owner\/(\S+)/);
  appendFileSync(join(folder, 'server.yml'), yaml);
  const server = await started([everytest, 'server'], folder, env);
  let token = '';
  const ask: OwnServer['ask'] = async (method, path, data) => {
    const headers = { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) };
    const answer = await fetch(`${server.address}/v1${path}`, { method, headers, body: data && JSON.stringify(data) });
    return { status: answer.status, body: await answer.json().catch(() => undefined) };
  };
  ({ token } = (await ask('POST', '/owner', { secret })).body);
  await ask('POST', '/accounts', { id: 'acme' });
  await ask('POST', '/accounts/acme/projects', { id: 'shop' });
  const { key } = (await ask('POST', '/accounts/acme/keys', { name: 'ci', project: 'shop' })).body;
  return { ask, key, end: () => ended(server.process) };
}
