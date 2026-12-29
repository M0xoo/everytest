// A plugin for EveryTest: which repository a CI job belongs to, here with a CI service of your own.
// That service gives each job a token of three parts with dots between them: `{"alg":"HS256"}`, what it says about the job,
// and the HMAC-SHA-256 of both, made with a key that both know. Each part is in base64url. This is a JSON Web Token.
// EveryTest writes a request per line to stdin, and reads an answer to each from stdout, all in JSON.
import { createHmac, timingSafeEqual } from 'node:crypto';
import { createInterface } from 'node:readline';

// This is the part to change: whether the token is a true one, and what it says.
function check({ key }, { token, audience }) {
  const [head, body, signature, ...more] = token.split('.');
  if (!signature || more.length) throw failure('invalid', 'this is not a token of our CI');
  const expected = createHmac('sha256', key).update(`${head}.${body}`).digest();
  const given = Buffer.from(signature, 'base64url');
  if (given.length !== expected.length || !timingSafeEqual(given, expected)) throw failure('invalid', 'the token is not signed by our CI');
  const { aud, exp, repository, repository_id: id } = JSON.parse(Buffer.from(body, 'base64url').toString());
  if (aud !== audience) throw failure('invalid', `the token is for ${aud}, and this server is ${audience}`);
  if (!(exp > Date.now() / 1000)) throw failure('invalid', 'the token is too old');
  if (!repository || !id) throw failure('invalid', 'the token names no repository');
  return { repository, id: String(id) };
}

const actions = { check };
const services = new Map();

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['ci'],
    options: [
      { name: 'key-env', description: 'The variable with the key that the CI service signs with' },
    ],
    actions: [
      { name: 'check', kind: 'read', description: 'Which repository a job belongs to' },
    ],
  }),

  open({ id, params: { options } }) {
    const key = process.env[options['key-env']];
    if (!key) throw failure('invalid', '`key-env` has to name a variable that is set');
    services.set(id, { key });
    return id;
  },

  call({ session, action, params }) {
    if (!Object.hasOwn(actions, action)) throw failure('unsupported', `unsupported action ${action}`);
    return actions[action](services.get(session), params);
  },

  close: ({ session }) => void services.delete(session),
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
