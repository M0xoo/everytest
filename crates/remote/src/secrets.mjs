// A plugin for EveryTest: knows the values of secrets, here from a JSON file such as { "SHOP_PASSWORD": "…" }.
// EveryTest writes a request per line to stdin, and reads an answer to each from stdout, all in JSON.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createInterface } from 'node:readline';

// This is the part to change: the value of a name, or nothing if there is none.
// `options` is what the config has beside `plugin`, such as { file: 'secrets.json' }.
async function value(name, { options, directory }) {
  const known = JSON.parse(readFileSync(resolve(directory, options.file ?? 'secrets.json'), 'utf8'));
  return known[name];
}

const sessions = new Map();

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['secrets'],
    options: [{ name: 'file', description: 'The JSON file with the values, from the folder of the config' }],
    actions: [{ name: 'get', kind: 'read', description: 'The value of a secret' }],
  }),

  open({ id, params }) {
    sessions.set(id, params);
    return id;
  },

  async call({ session, action, params }) {
    if (action !== 'get') throw failure('unsupported', `unsupported action ${action}`);
    const found = await value(params.name, sessions.get(session));
    if (found === undefined) throw failure('invalid', `there is no ${params.name}`);
    return found;
  },

  close: ({ session }) => void sessions.delete(session),
};

const failure = (code, message) => Object.assign(new Error(message), { code });
const send = message => process.stdout.write(JSON.stringify(message) + '\n');

for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, ...request } = JSON.parse(line);
  if (method === 'shutdown') break;
  try {
    send({ id, result: (await methods[method]?.({ id, ...request })) ?? null });
  } catch (error) {
    send({ id, error: { code: ['invalid', 'unsupported'].includes(error.code) ? error.code : 'internal', message: error.message } });
  }
}
