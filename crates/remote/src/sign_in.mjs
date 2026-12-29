// A plugin for EveryTest: how people sign in to `everytest server`, here with a page of your own that knows them already.
// That page gets `back` and `state`, and sends the browser to `back` with `state`, `id`, `name` and `proof`: the
// HMAC-SHA-256 of `state`, `id` and `name` with a line break between them, as hex, made with a key that both know.
// EveryTest writes a request per line to stdin, and reads an answer to each from stdout, all in JSON.
import { createHmac, timingSafeEqual } from 'node:crypto';
import { createInterface } from 'node:readline';

// This is the part to change: the page the browser goes to, and who came back from it.
// What is `kept` comes back to `finish`, and the browser never sees it.
function begin({ page }, { back, state }) {
  const url = new URL(page);
  url.searchParams.set('back', back);
  url.searchParams.set('state', state);
  return { url: url.href, kept: state };
}

function finish({ key }, { kept, query: { id, name, proof } }) {
  if (!id || !name || !proof) throw failure('invalid', 'the page did not say who you are');
  const expected = createHmac('sha256', key).update([kept, id, name].join('\n')).digest();
  const given = Buffer.from(proof, 'hex');
  if (given.length !== expected.length || !timingSafeEqual(given, expected)) throw failure('invalid', 'the proof is wrong');
  return { id, name };
}

const actions = { begin, finish };
const ways = new Map();

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['sign-in'],
    options: [
      { name: 'page', description: 'The address of the page that knows people' },
      { name: 'key-env', description: 'The variable with the key that the page knows too' },
    ],
    actions: [
      { name: 'begin', kind: 'read', description: 'Where the browser has to go' },
      { name: 'finish', kind: 'read', description: 'Who came back' },
    ],
  }),

  open({ id, params: { options } }) {
    if (!options.page) throw failure('invalid', 'the option `page` is missing');
    const key = process.env[options['key-env']];
    if (!key) throw failure('invalid', '`key-env` has to name a variable that is set');
    ways.set(id, { page: options.page, key });
    return id;
  },

  call({ session, action, params }) {
    if (!Object.hasOwn(actions, action)) throw failure('unsupported', `unsupported action ${action}`);
    return actions[action](ways.get(session), params);
  },

  close: ({ session }) => void ways.delete(session),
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
