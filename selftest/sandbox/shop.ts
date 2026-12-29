// A project with an everytest.yml. What its runs leave is looked at from outside of EveryTest: files, ports and processes.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync } from 'node:fs';
import { connect } from 'node:net';
import { join } from 'node:path';
import { everytest, Project, test as base } from '../project';

export { everytest, expect, freePort } from '../project';

const SERVER = `import { createServer } from 'node:http'; import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
writeFileSync(process.env.SEEN + '/server-' + process.pid, process.env.PORT);
createServer((request, response) => {
  if (request.url === '/die') process.exit(3);
  if (request.url === '/env') return response.end(JSON.stringify(process.env));
  if (request.method === 'POST') appendFileSync('orders', 'x');
  response.end(readFileSync('orders', 'utf8'));
}).listen(process.env.PORT, '127.0.0.1');`;

const YML = (seen: string) => `sandbox:
  setup:
    run: printf x >> ${seen}/setups; printf '' > orders
    when: [lock]
  app:
    run: exec node server.mjs
    ready: "http://127.0.0.1:{port}"
  env: { URL: "{app.url}", SEEN: ${seen} }
  secrets: [SHOP_KEY]
`;

const SPEC = `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
test('orders', async ({ request }) => {
  const url = process.env.URL!;
  await request.post(url);
  await new Promise((resolve) => setTimeout(resolve, 1500));
  expect(await (await request.get(url)).text()).toBe('x');
  writeFileSync('left.txt', 'from the test');
});`;

export class Shop {
  directory: string;
  seen: string;
  env: Record<string, string | null>;

  constructor(private project: Project) {
    this.directory = project.at('shop');
    this.seen = project.at('seen');
    this.env = { HOME: project.at('home'), SHOP_KEY: 'marked-key-4711' };
    for (const folder of [this.directory, this.seen, project.at('home')]) mkdirSync(folder, { recursive: true });
    this.write({ 'everytest.yml': YML(this.seen), 'server.mjs': SERVER, lock: '1', 'a.spec.ts': SPEC });
  }

  write(files: Record<string, string>) {
    this.project.write(Object.fromEntries(Object.entries(files).map(([name, text]) => [`shop/${name}`, text])));
  }

  edit(name: string, from: string, to: string) {
    this.project.edit(`shop/${name}`, from, to);
  }

  run(given: string[], env: Record<string, string | null> = {}) {
    // From a shell, as the folder is another one than that of the project.
    return this.project.run(['sh', '-c', 'cd shop && exec "$0" "$@"', everytest, ...given], { ...this.env, ...env });
  }

  check(...given: string[]) {
    return this.run(['check', ...given]);
  }

  /** Sends lines to `everytest mcp` and hangs up once the second call is answered. */
  ask(lines: string) {
    const script = 'cd shop && { printf "%s\\n" "$1"; while ! grep -q "\\"id\\":2" answers 2>/dev/null; do sleep 0.1; done; } | "$0" mcp | tee answers';
    return this.project.run(['sh', '-c', script, everytest, lines], this.env);
  }

  setups() {
    return existsSync(join(this.seen, 'setups')) ? this.project.read('seen/setups').length : 0;
  }

  /** The servers that were started, by their process, with the ports they listened on. */
  servers() {
    const files = readdirSync(this.seen).filter((name) => name.startsWith('server-'));
    return files.map((name) => ({ process: Number(name.slice(7)), port: Number(this.project.read(`seen/${name}`)) }));
  }

  /** Which of them still run or listen. */
  async left() {
    const left: string[] = [];
    for (const { process: id, port } of this.servers()) {
      if (isRunning(id)) left.push(`process ${id}`);
      if (await listens(port)) left.push(`port ${port}`);
    }
    return left;
  }
}

export function isRunning(id: number) {
  try {
    return !execFileSync('ps', ['-o', 'stat=', '-p', String(id)], { encoding: 'utf8' }).startsWith('Z');
  } catch {
    return false;
  }
}

const listens = (port: number) =>
  new Promise<boolean>((resolve) => {
    const socket = connect(port, '127.0.0.1', () => {
      socket.destroy();
      resolve(true);
    });
    socket.on('error', () => resolve(false));
  });

export const test = base.extend<{ shop: Shop }>({
  shop: async ({ project }, use) => {
    const shop = new Shop(project);
    await use(shop);
    await shop.run(['stop', '--all']);
  },
});
