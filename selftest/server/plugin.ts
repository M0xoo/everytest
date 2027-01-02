// Talks to a plugin as EveryTest does.
import { spawn } from 'node:child_process';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';

export class Plugin {
  child: ReturnType<typeof spawn>;
  waiting = new Map<number, (message: any) => void>();
  last = 0;
  session?: number;

  constructor(name: string, env: Record<string, string>) {
    this.child = spawn(join(dirname(process.env.EVERYTEST_UNDER_TEST!), `everytest-${name}`), [], { env: { ...process.env, ...env }, stdio: ['pipe', 'pipe', 'inherit'] });
    createInterface({ input: this.child.stdout! }).on('line', line => {
      // Versions can have more digits than a number here, and only have to come back as they were.
      const message = JSON.parse(line.replace(/"version":(\d+)/g, '"version":"$1"'));
      this.waiting.get(message.id)?.(message);
    });
  }

  async ask(method: string, more: object): Promise<any> {
    const id = ++this.last;
    const answer = new Promise<any>(resolve => this.waiting.set(id, resolve));
    this.child.stdin!.write(`${JSON.stringify({ id, method, session: this.session, ...more }).replace(/"version":"(\d+)"/g, '"version":$1')}\n`);
    const { result, error } = await answer;
    if (error) throw new Error(error.message);
    return result ?? null;
  }

  call = (action: string, params: object) => this.ask('call', { action, params });
}

interface Entry { key: string; value: any; version: number }
interface Change { key: string; version?: number | null; value?: any; expires?: number }

/** One that keeps entries. It is here as both have to be on the same side, in Rust or in Node. */
export class Store extends Plugin {
  read = (key: string): Promise<Entry | null> => this.call('read', { key });
  list = (group: string, limit = 1000, after?: string): Promise<Entry[]> => this.call('list', { group, limit, after });
  write = (...changes: Change[]): Promise<boolean> => this.call('write', { changes: changes.map(change => ({ version: null, value: null, ...change })) });
}
