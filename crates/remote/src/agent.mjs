// A plugin for EveryTest: an agent that works for `everytest fix`, here any command that reads its task from stdin.
// EveryTest writes a request per line to stdin, and reads an answer to each from stdout, all in JSON.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';

// This is the part to change: do `task` in `folder`, and answer what there is to say about it. `tools` are servers of the
// Model Context Protocol, each with `name` and `command`. `step` shows people what happens. `signal` says that it has to end.
async function work({ run }, { folder, task, tools }, { step, signal }) {
  const agent = spawn(run, { cwd: folder, shell: true, stdio: ['pipe', 'pipe', 'inherit'] });
  signal.addEventListener('abort', () => agent.kill());
  agent.stdin.on('error', () => {}).end(task);
  const ended = new Promise((resolve, reject) => agent.on('error', reject).on('exit', resolve));
  const output = createInterface({ input: agent.stdout });
  // What the agent left running has the same output, and may never end.
  agent.on('exit', () => setTimeout(() => output.close(), 1000));
  const lines = [];
  for await (const line of output) {
    step(line);
    lines.push(line);
  }
  const code = await ended;
  if (code !== 0) throw new Error(`the agent ended with ${code}`);
  return { said: lines.slice(-20).join('\n') };
}

const sessions = new Map();

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['agent'],
    options: [{ name: 'run', description: 'The command of the agent' }],
    actions: [{ name: 'work', kind: 'act', description: 'Does a task in a folder' }],
  }),

  open({ id, params: { options } }) {
    if (!options.run) throw failure('invalid', 'the option `run` is missing');
    sessions.set(id, { options, ending: new AbortController() });
    return id;
  },

  call({ session, action, params }) {
    if (action !== 'work') throw failure('unsupported', `unsupported action ${action}`);
    const { options, ending } = sessions.get(session);
    const step = text => send({ session, event: 'step', data: { text } });
    return work(options, params, { step, signal: ending.signal });
  },

  close({ session }) {
    sessions.get(session)?.ending.abort();
    sessions.delete(session);
  },
};

const failure = (code, message) => Object.assign(new Error(message), { code });
const send = message => process.stdout.write(JSON.stringify(message) + '\n');

async function answer({ id, method, ...request }) {
  try {
    send({ id, result: (await methods[method]?.({ id, ...request })) ?? null });
  } catch (error) {
    send({ id, error: { code: ['invalid', 'unsupported'].includes(error.code) ? error.code : 'internal', message: error.message } });
  }
}

for await (const line of createInterface({ input: process.stdin })) {
  const request = JSON.parse(line);
  if (request.method === 'shutdown') break;
  // Not waited for, as `close` has to be heard while the agent works.
  answer(request);
}
for (const { ending } of sessions.values()) ending.abort();
process.exit();
