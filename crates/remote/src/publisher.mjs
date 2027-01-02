// A plugin for EveryTest: it shows people a repair that `everytest fix` has proven, here as a file in a folder of your choice.
// EveryTest writes a request per line to stdin, and reads an answer to each from stdout, all in JSON.
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

// This is the part to change. All texts can hold anything that a page or an agent said, so they are shown as they are: here
// indented, which Markdown takes for code.
function propose({ to }, { base, branch, files, test, cause, seen, said }) {
  const file = join(to, `${branch.replaceAll('/', '-')}.md`);
  const state = existsSync(file) ? 'renewed' : 'opened';
  const quoted = text => text.split('\n').map(line => `    ${line}`).join('\n');
  const parts = files.map(({ path, content }) => `${quoted(path)}\n\n${content === null ? 'is gone' : quoted(Buffer.from(content, 'base64').toString())}`);
  const why = [test, cause, ...seen, `The agent says, and nobody checked it: ${said}`].map(quoted);
  writeFileSync(file, [`# A repair for ${base}`, ...why, '## The files', ...parts].join('\n\n') + '\n');
  return { state, url: file };
}

const sessions = new Map();

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['publisher'],
    // Variables with a token, such as OUR_TOKEN. The agent and the tests it changed do not get them.
    keeps: [],
    options: [{ name: 'to', description: 'The folder for the repairs' }],
    actions: [{ name: 'propose', kind: 'act', description: 'Writes a repair to a file' }],
  }),

  // An agent works after this, for money. So whatever would be in the way later has to fail here.
  open({ id, params: { directory, options } }) {
    if (!options.to) throw failure('invalid', 'the option `to` is missing');
    const to = resolve(directory, options.to);
    mkdirSync(to, { recursive: true });
    sessions.set(id, { to });
    return id;
  },

  call({ session, action, params }) {
    if (action !== 'propose') throw failure('unsupported', `unsupported action ${action}`);
    return propose(sessions.get(session), params);
  },

  close({ session }) {
    sessions.delete(session);
  },
};

const failure = (code, message) => Object.assign(new Error(message), { code });

for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, ...request } = JSON.parse(line);
  if (method === 'shutdown') break;
  let answer;
  try {
    answer = { id, result: methods[method]?.({ id, ...request }) ?? null };
  } catch (error) {
    answer = { id, error: { code: ['invalid', 'unsupported'].includes(error.code) ? error.code : 'internal', message: error.message } };
  }
  process.stdout.write(JSON.stringify(answer) + '\n');
}
