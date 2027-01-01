// Speaks to the plugin as EveryTest does.
import { type ChildProcess, spawn } from 'node:child_process';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { everytest } from '../project';

type Ended = { out: string; said: string; code?: number; lost?: string };

export class Plugin {
  process: ChildProcess;
  private count = 0;
  private answers = new Map<number, (answer: any) => void>();
  private listeners = new Map<string, (event: any) => void>();

  constructor(cache: string) {
    this.process = spawn(join(dirname(everytest), 'everytest-vm'), { env: { ...process.env, XDG_CACHE_HOME: cache }, stdio: ['pipe', 'pipe', 'inherit'] });
    createInterface({ input: this.process.stdout! }).on('line', (line) => {
      const message = JSON.parse(line);
      if (message.event) this.listeners.get(String(message.session))?.(message);
      else this.answers.get(message.id)?.(message);
    });
  }

  private async ask(method: string, more: object) {
    const id = ++this.count;
    const answered = new Promise<any>((resolve) => this.answers.set(id, resolve));
    this.process.stdin!.write(`${JSON.stringify({ id, method, ...more })}\n`);
    const { error, result } = await answered;
    if (error) throw new Error(error.message);
    return result;
  }

  async open(options: object = {}) {
    if (!this.count) await this.ask('hello', { params: { protocol: 1 } });
    return this.ask('open', { params: { directory: '/', options } });
  }

  close(session: unknown) {
    return this.ask('close', { session });
  }

  keep(session: unknown, name: string) {
    return this.ask('call', { session, action: 'keep', params: { name } });
  }

  /** Runs a line of a shell in the machine. */
  async run(session: unknown, command: string): Promise<Ended> {
    const ended: Ended = { out: '', said: '' };
    const over = new Promise<void>((resolve) => {
      this.listeners.set(String(session), ({ event, data }) => {
        if (event === 'data') ended.out += Buffer.from(data.data, 'base64');
        else if (event === 'said') ended.said += `${data.text}\n`;
        else resolve(void Object.assign(ended, data));
      });
    });
    await this.ask('call', { session, action: 'start', params: { command } });
    await over;
    return ended;
  }

  /** Hangs up, as EveryTest does at its end. */
  async end() {
    const gone = new Promise((resolve) => this.process.once('exit', resolve));
    this.process.stdin!.end();
    await gone;
  }
}
