// A stand-in for an agent that speaks the Agent Client Protocol. No model runs here. The first argument is what it does, the
// second a file that keeps what it was told.
import { spawn } from 'node:child_process';
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';

const [, , way, log] = process.argv;
const keep = told => appendFileSync(log, `${JSON.stringify(told)}\n`);
const send = message => process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`);
const waiting = new Map();
let asked = 0;
let prompts = 0;

const ask = (method, params) => new Promise(resolve => {
  const id = `agent-${++asked}`;
  waiting.set(id, resolve);
  send({ id, method, params: { sessionId: 's', ...params } });
});
const tell = (sessionUpdate, update) => send({ method: 'session/update', params: { sessionId: 's', update: { sessionUpdate, ...update } } });
const say = text => tell('agent_message_chunk', { content: { type: 'text', text } });
const act = title => tell('tool_call', { toolCallId: title, title });
const spend = amount => tell('usage_update', { used: 1000, size: 200000, cost: { amount, currency: 'USD' } });
const edit = (from, to) => {
  const text = readFileSync('order.spec.ts', 'utf8');
  if (!text.includes(from)) throw new Error(`not there: ${from}`);
  writeFileSync('order.spec.ts', text.replace(from, to));
};
const may = (path, kinds = ['allow_always', 'allow_once', 'reject_once']) => ask('session/request_permission', {
  toolCall: { toolCallId: 'a', title: 'Edit', kind: 'edit', locations: [{ path }] },
  options: kinds.map(kind => ({ kind, name: kind, optionId: `the ${kind}` })),
});

const ways = {
  async repairs() {
    act('Edits order.spec.ts');
    if (prompts === 1) edit(".toHaveText('placed', ", '.toBeAttached(');
    else {
      edit('.toBeAttached(', ".toHaveText('placed', ");
      edit("name: 'Order'", "name: 'Buy'");
    }
    say('The button is ');
    say('called Buy.');
    spend(prompts === 1 ? 0.25 : 0.75);
  },
  async writes() { writeFileSync('done.txt', 'done'); },
  async asks() {
    for (const given of [['a.spec.ts'], ['../a.spec.ts'], ['a.spec.ts', ['allow_always']]]) keep(await may(...given));
    keep(await ask('fs/read_text_file', { path: 'a.spec.ts' }));
  },
  async talks() {
    process.stdout.write('Welcome to the agent\n{"half":\n\n');
    tell('something_new', { content: 1 });
    say('I will look at it.');
    act('Reads\u001b[2J a.spec.ts\nand more');
    say(`${'x'.repeat(3 << 20)}\n`);
    say('It is the button.');
  },
  async names() {
    const call = (toolCallId, title, status) => tell('tool_call', { toolCallId, title, status });
    const goes = (toolCallId, update) => tell('tool_call_update', { toolCallId, ...update });
    call('a', 'bash', 'pending');
    call('b', 'edit', 'pending');
    call('c', 'read', 'pending');
    goes('a', { title: 'ls\nand more', status: 'pending' });
    goes('b', { status: 'failed' });
    goes('a', { status: 'in_progress' });
    goes('a', { title: 'ls, done', status: 'completed' });
  },
  async refuses() { return 'refusal'; },
  async tires() { say('Half of it is done.'); return 'max_tokens'; },
  async breaks() { console.error('no credit left'); process.exit(7); },
  async hangs() {
    const child = spawn(process.execPath, ['-e', 'setTimeout(() => {}, 60000)'], { stdio: 'ignore' });
    keep({ pids: [process.pid, child.pid] });
    act('Waits');
    await new Promise(() => {});
  },
};

const methods = {
  initialize(params) {
    keep(params);
    if (way === 'newer') throw { code: -32022, message: 'Unsupported protocol version', data: { requested: 1, supported: [2] } };
    return { protocolVersion: way === 'older' ? 0 : 1, authMethods: [{ id: 'web', name: 'Sign in on the web' }] };
  },
  'session/new'(params) {
    keep(params);
    if (way === 'stranger') throw { code: -32000, message: 'Authentication required' };
    return { sessionId: 's' };
  },
  async 'session/prompt'(params) {
    prompts += 1;
    keep(params);
    return { stopReason: (await ways[way]()) ?? 'end_turn' };
  },
};

for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, params, result, error } = JSON.parse(line);
  if (!method) {
    waiting.get(id)?.(result ?? error);
    continue;
  }
  Promise.resolve().then(() => methods[method](params)).then(
    result => send({ id, result }),
    error => send({ id, error: { code: error.code ?? -32603, message: error.message } }),
  );
}
