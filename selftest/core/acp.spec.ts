// Has a stand-in speak the Agent Client Protocol with the plugin `acp`, which is asked over the messages that any plugin gets.
import { spawn } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { everytest, expect, test as base } from '../project';

const AGENT = join(import.meta.dirname, 'acp-agent.mjs');
const PLUGIN = join(dirname(everytest), `everytest-acp${process.platform === 'win32' ? '.exe' : ''}`);

type Message = { id?: number; result?: any; error?: { code: string; message: string }; event?: string; data?: any };

class Acp {
  steps: string[] = [];
  private process = spawn(PLUGIN, [], { stdio: ['pipe', 'pipe', 'inherit'] });
  private waiting = new Map<number, (message: Message) => void>();
  private last = 0;

  constructor(private log: string, private folder: string) {
    createInterface({ input: this.process.stdout }).on('line', (line) => {
      const message: Message = JSON.parse(line);
      if (message.event === 'step') this.steps.push(message.data.text);
      else this.waiting.get(message.id!)?.(message);
    });
  }

  ask(method: string, rest: object = {}): Promise<Message> {
    const id = ++this.last;
    this.process.stdin.write(`${JSON.stringify({ id, method, ...rest })}\n`);
    return new Promise((resolve) => this.waiting.set(id, resolve));
  }

  async open(way: string) {
    const run = `node "${AGENT}" ${way} "${this.log}"`;
    const { result } = await this.ask('open', { params: { directory: this.folder, options: { run } } });
    return result as number;
  }

  work(session: number, task = 'Mend it') {
    const tools = [{ name: 'everytest', command: ['everytest', 'mcp'] }];
    return this.ask('call', { session, action: 'work', params: { folder: this.folder, task, tools } });
  }

  async does(way: string) {
    return this.work(await this.open(way));
  }

  /** What the agent was told. */
  heard(): any[] {
    return existsSync(this.log) ? readFileSync(this.log, 'utf8').trim().split('\n').map((line) => JSON.parse(line)) : [];
  }

  end() {
    this.process.stdin.end();
  }
}

const test = base.extend<{ acp: Acp }>({
  acp: async ({ project }, use) => {
    project.write({ 'work/a.spec.ts': '' });
    const acp = new Acp(project.at('heard'), project.at('work'));
    await use(acp);
    acp.end();
  },
});

test('tells the agent where it works, with which tools and what to do', async ({ acp, project }) => {
  const session = await acp.open('writes');
  expect((await acp.work(session)).result).toEqual({ said: '' });
  expect(project.read('work/done.txt')).toBe('done');
  const [hello, begun, prompt] = acp.heard();
  expect(hello).toMatchObject({ protocolVersion: 1, clientCapabilities: {}, clientInfo: { name: 'everytest' } });
  expect(begun).toEqual({ cwd: project.at('work'), mcpServers: [{ name: 'everytest', command: 'everytest', args: ['mcp'], env: [] }] });
  expect(prompt).toEqual({ sessionId: 's', prompt: [{ type: 'text', text: 'Mend it' }] });
  // The same agent goes on, as it knows what was before.
  await acp.work(session, 'Once more');
  expect(acp.heard().slice(3)).toEqual([{ sessionId: 's', prompt: [{ type: 'text', text: 'Once more' }] }]);
});

test('allows once what is in the folder, and leaves no request without an answer', async ({ acp }) => {
  expect((await acp.does('asks')).error).toBeUndefined();
  const chosen = (optionId: string) => ({ outcome: { outcome: 'selected', optionId } });
  expect(acp.heard().slice(3)).toEqual([
    chosen('the allow_once'),
    chosen('the reject_once'),
    { outcome: { outcome: 'cancelled' } },
    { code: -32601, message: 'fs/read_text_file is not there' },
  ]);
});

test('shows what the agent does, and keeps its last words', async ({ acp }) => {
  const { result } = await acp.does('talks');
  expect(acp.steps).toEqual(['Reads\u001b[2J a.spec.ts']);
  expect(result.said).toHaveLength((3 << 20) + '\nIt is the button.'.length);
  expect(result.said).toMatch(/x\nIt is the button\.$/);
});

test('names a thing as the agent does once it begins', async ({ acp }) => {
  await acp.does('names');
  expect(acp.steps).toEqual(['edit', 'ls', 'read']);
});

test('says why an agent could not work', async ({ acp }) => {
  const why = async (way: string) => (await acp.does(way)).error?.message;
  expect(await why('stranger')).toMatch(/nobody is signed in to the agent .*Sign in with it first \(Sign in on the web\)/);
  expect(await why('newer')).toContain('speaks another version of the Agent Client Protocol, and we speak version 1');
  expect(await why('older')).toContain('speaks version 0 of the Agent Client Protocol, and we speak version 1');
  expect(await why('refuses')).toContain('refused the task');
  expect(await why('breaks')).toContain('ended before it answered: no credit left');
  expect((await acp.does('tires')).result.said).toBe('Half of it is done.\nThe agent stopped: it has no tokens left for this.');
});

test('ends the agent when its time is over', async ({ acp, project }) => {
  const session = await acp.open('hangs');
  const answer = acp.work(session);
  await expect.poll(() => acp.steps).toEqual(['Waits']);
  await acp.ask('close', { session });
  expect((await answer).error?.code).toBe('closed');
  const [agent] = acp.heard().at(-1).pids;
  // Node looks for it, as EveryTest has no process.kill() on Windows yet. It exits with 0 while the agent runs.
  await expect.poll(async () => (await project.run(['node', '-e', `process.kill(${agent}, 0)`])).exitCode).toBe(1);
});
