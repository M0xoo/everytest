// A server of its own for each worker, a service to sign in with, and people with a home and a browser of their own.
import { type ChildProcess, execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test as base, expect } from 'everytest';
import { freePort } from '../project';
import { place } from './aws';

export { expect };

export const everytest = process.env.EVERYTEST_UNDER_TEST!;
if (!everytest) throw new Error('EVERYTEST_UNDER_TEST has to be the path of the everytest to test');

export const SECRET = 'the-secret-of-the-stand-in';

/** One server that goes on, a new one for each request, as where only a function runs, or one that keeps all in DynamoDB and S3. */
export type Shape = 'server' | 'calls' | 'aws';

export interface Server {
  folder: string;
  /** What it finds in its environment. */
  env: Record<string, string>;
  address: string;
  /** Where people sign in, and CI jobs get their tokens. */
  service: string;
  stop(): Promise<void>;
  start(): Promise<void>;
  /** Starts another one with the same store. */
  twin(): Promise<{ address: string; process: ChildProcess }>;
}

/** What looks into the file of the storage has nothing to look at where that is DynamoDB. */
export function onlyWithFile(folder: string) {
  base.skip(!existsSync(join(folder, 'everytest.db')), 'what it knows is in no file here');
}

/** All that the store has on disk. A server that ends takes some of the files away, and what was in them is in the others then. */
export function onDisk({ folder }: Server): string {
  onlyWithFile(folder);
  for (let tries = 0; ; tries++) {
    const files = readdirSync(folder).filter(name => name.startsWith('everytest.db'));
    try {
      return files.map(name => readFileSync(join(folder, name), 'latin1')).join('\n');
    } catch (error) {
      if (tries === 100) throw error;
    }
  }
}

export interface Person {
  home: string;
  env: Record<string, string>;
  run(given: string[], more?: Record<string, string>): Promise<{ stdout: string; stderr: string; exitCode: number }>;
  /** The token that the command keeps for a server, or nothing. */
  token(address?: string): string | undefined;
}

/** Starts a program and waits for the address that it says it listens on. */
export async function started(command: string[], cwd: string, env: Record<string, string>): Promise<{ process: ChildProcess; address: string }> {
  const child = spawn(command[0], command.slice(1), { cwd, env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'] });
  let said = '';
  const address = await new Promise<string>((resolve, reject) => {
    const hear = (data: Buffer) => {
      said += data;
      const found = said.match(/listening on (http:\S+)/);
      if (found) resolve(found[1]);
    };
    child.stdout.on('data', hear);
    child.stderr.on('data', hear);
    child.on('error', reject);
    child.on('exit', code => reject(new Error(`${command.join(' ')} ended with ${code}\n${said}`)));
  });
  return { process: child, address };
}

export async function ended(child: ChildProcess) {
  if (child.exitCode !== null || child.signalCode !== null) return;
  const exit = new Promise(resolve => child.once('exit', resolve));
  child.kill();
  await exit;
}

/** Puts a disk of 400 MB at `folder`, and answers how to take it away. */
export function disk(folder: string): () => void {
  mkdirSync(folder);
  if (process.platform === 'darwin') {
    const image = `${folder}.sparseimage`;
    execFileSync('hdiutil', ['create', '-quiet', '-size', '400m', '-type', 'SPARSE', '-fs', 'HFS+', image]);
    execFileSync('hdiutil', ['attach', '-quiet', '-nobrowse', '-mountpoint', folder, image]);
    return () => void execFileSync('hdiutil', ['detach', '-quiet', '-force', folder]);
  }
  execFileSync('sudo', ['-n', 'mount', '-t', 'tmpfs', '-o', 'size=400m,mode=777', 'tmpfs', folder]);
  return () => void execFileSync('sudo', ['-n', 'umount', '-l', folder]);
}

/** The machines of machines.mjs have their homes elsewhere, as the way there has to be short. */
export function removeMachines(folder: string) {
  for (const name of readdirSync(folder)) if (name.endsWith('.home')) rmSync(readFileSync(join(folder, name), 'utf8'), { recursive: true, force: true });
}

/** Machines like those of AWS Lambda, in a folder. */
export const lambda = (folder: string) =>
  started(['node', join(__dirname, 'lambda.mjs'), folder, new URL(process.env.SELFTEST_DYNAMODB!).origin], folder, {});

/** A server with a folder and a service of its own. `more` is what its server.yml has besides. */
export async function serve(shape: Shape, more: string | ((folder: string, table?: string) => string | Promise<string>) = ''): Promise<Server & { end(): Promise<void> }> {
  const results = join(__dirname, '.everytest/servers');
  mkdirSync(results, { recursive: true });
  const folder = mkdtempSync(join(results, 'server-'));
  const kept = shape === 'aws' ? await place() : undefined;
  // All that it asks is on this computer, where no proxy leads. Nobody listens at this one.
  const nowhere = 'http://127.0.0.1:1';
  const env = { STAND_IN_SECRET: SECRET, HTTP_PROXY: nowhere, http_proxy: nowhere, NO_PROXY: '', no_proxy: '', ...kept?.env };
  const service = await started(['node', join(__dirname, 'stand-in.mjs')], folder, { STAND_IN_SECRET: SECRET });
  const rest = typeof more === 'string' ? more : await more(folder, kept?.name);
  writeFileSync(
    join(folder, 'server.yml'),
    `listen: 127.0.0.1:${await freePort()}
${kept?.storage ?? 'storage: { plugin: storage, file: everytest.db }'}
sign-in:
  stand-in:
    plugin: oauth
    title: The stand-in
    client-id: everytest
    client-secret: { secret: STAND_IN_SECRET }
    authorize-url: ${service.address}/authorize
    token-url: ${service.address}/token
    person-url: ${service.address}/person
    scope: ""
    id: id
    name: login
    since: created_at
ci:
  stand-in: { plugin: oidc, issuer: "${service.address}", repository: repository, id: repository_id }
${kept && !rest.includes('files:') ? `${kept.files}\n` : ''}${rest}`,
  );
  const command = shape === 'calls' ? ['node', join(__dirname, 'calls.mjs'), everytest] : [everytest, 'server'];
  const start = () => started(command, folder, env);
  let running = await start().catch(async error => {
    await ended(service.process);
    throw error;
  });
  return {
    folder,
    env,
    address: running.address,
    service: service.address,
    stop: () => ended(running.process),
    async start() {
      running = await start();
    },
    pid: () => running.process.pid!,
    twin() {
      const config = readFileSync(join(folder, 'server.yml'), 'utf8');
      writeFileSync(join(folder, 'twin.yml'), config.replace(/listen: .*/, 'listen: 127.0.0.1:0'));
      return started([everytest, 'server', 'twin.yml'], folder, env);
    },
    async end() {
      await ended(running.process);
      await ended(service.process);
      removeMachines(folder);
    },
  };
}

export const test = base.extend<{ person: (name: string) => Person }, { shape: Shape; server: Server }>({
  shape: ['server', { option: true, scope: 'worker' }],
  server: [
    async ({ shape }, use) => {
      const server = await serve(shape);
      await use(server);
      await server.end();
    },
    { scope: 'worker' },
  ],
  person: async ({ server, terminal }, use, info) => {
    await use(name => {
      const home = info.outputPath(name);
      const bin = join(home, 'bin');
      mkdirSync(bin, { recursive: true });
      // The browser: it follows every page to the end, as somebody who is signed in to the service already.
      const browser = `#!/bin/sh\nexec curl -sSL \${PERSON:+-H "x-person: $PERSON"} "$1" -o "$HOME/page.txt"\n`;
      for (const program of ['open', 'xdg-open']) writeFileSync(join(bin, program), browser, { mode: 0o755 });
      const env = {
        PATH: `${bin}:${process.env.PATH}`,
        HOME: home,
        XDG_CONFIG_HOME: join(home, '.config'),
        XDG_CACHE_HOME: join(home, '.cache'),
        EVERYTEST_SERVER: server.address,
        PERSON: name,
      };
      return {
        home,
        env,
        run: (given, more = {}) => terminal.exec([everytest, ...given], { cwd: home, env: { ...env, ...more } }),
        token(address = server.address) {
          return JSON.parse(readFileSync(join(home, '.config/everytest/servers.json'), 'utf8'))[address]?.token;
        },
      };
    });
  },
});

/** Goes to a page and answers where it sends the browser. */
export async function next(request: any, url: string, person?: string): Promise<string> {
  const answer = await request.get(url, { maxRedirects: 0, headers: person ? { 'x-person': person } : {} });
  expect(answer.status(), await answer.text()).toBe(302);
  return answer.headers().location;
}

export interface Somebody {
  id: string;
  /** The account of their own. */
  account: string;
  token: string;
  /** Asks the server as this person, and answers the status and what it said. */
  ask(method: string, path: string, data?: object): Promise<{ status: number; body: any }>;
}

/** Signs somebody in on the pages of the server, and answers their token. */
async function signIn(server: Server, name: string): Promise<string> {
  const visit = (url: string, headers: Record<string, string> = {}) => fetch(url, { redirect: 'manual', headers });
  const left = await visit(`${server.address}/v1/sign-in/stand-in?page=/`);
  const agreed = await visit(left.headers.get('location')!, { 'x-person': name });
  const back = await visit(agreed.headers.get('location')!, { cookie: left.headers.get('set-cookie')!.split(';')[0] });
  return back.headers.get('set-cookie')!.match(/=([^;]+)/)![1];
}

/** Signs somebody in with the command, and goes on with their token. */
export async function enter(server: Server, person: (name: string) => Person, request: any, name: string): Promise<Somebody> {
  let token: string;
  if (process.platform === 'win32') {
    // There the command opens the browser of the system, and nothing can take its place.
    token = await signIn(server, name);
  } else {
    const somebody = person(name);
    const { exitCode, stderr } = await somebody.run(['login'], { EVERYTEST_SERVER: server.address });
    expect(exitCode, stderr).toBe(0);
    token = somebody.token(server.address)!;
  }
  const authorization = `Bearer ${token}`;
  const ask = async (method: string, path: string, data?: object) => {
    const answer = await request.fetch(`${server.address}/v1${path}`, { method, headers: { authorization }, ...(data ? { data } : {}) });
    return { status: answer.status(), body: await answer.json() };
  };
  const { id, accounts } = (await ask('GET', '/me')).body;
  return { id, account: accounts.find((account: { own: boolean }) => account.own).id, token, ask };
}

/** Brings somebody into a team, as its owner and they would. */
export async function bring(owner: Somebody, team: string, somebody: Somebody, name: string, role: string) {
  const invited = await owner.ask('POST', `/accounts/${team}/invitations`, { who: name, how: 'stand-in', role });
  expect(invited.status).toBe(200);
  expect(await somebody.ask('POST', new URL(invited.body.link).pathname.replace('/join/', '/invitations/'))).toMatchObject({ status: 200 });
}
