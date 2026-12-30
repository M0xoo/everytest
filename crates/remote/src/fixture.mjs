// A plugin for EveryTest: gives tests something to test, here the text files of a folder.
// EveryTest writes a request per line to stdin, and reads an answer to each from stdout, all in JSON.
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as sleep } from 'node:timers/promises';

// This is the part to change. A test has each of these as a method, and `args` is what it calls it with.
// `act` does something, `read` answers something, and `expect` waits until something is so: `await expect(NAME).toHaveFile('a.txt')`.
const actions = {
  write: {
    kind: 'act',
    description: 'Write a file: its name and its text',
    run: ({ folder }, [name, text]) => writeFileSync(join(folder, name), text),
  },
  read: {
    kind: 'read',
    description: 'The text of a file',
    run: ({ folder }, [name]) => readFileSync(join(folder, name), 'utf8'),
  },
  toHaveFile: {
    kind: 'expect',
    description: 'There is a file with this name',
    async run({ folder }, [name], { not, timeout }) {
      const end = Date.now() + timeout;
      while (readdirSync(folder).includes(name) === not) {
        if (Date.now() >= end) throw failure('timeout', `there is ${not ? 'a' : 'no'} file ${name}, only ${readdirSync(folder).join(', ')}`);
        await sleep(20);
      }
    },
  },
  // Is called when a test fails, and what it answers is shown with the failure.
  view: {
    kind: 'read',
    description: 'What there is to see',
    run: ({ folder }) => ({ title: folder, lines: readdirSync(folder) }),
  },
};

// `options` is what the config has under `use` as `NAMEOptions`, such as { folder: 'files' }.
function begin(directory, options) {
  const folder = resolve(directory, options.folder ?? 'files');
  mkdirSync(folder, { recursive: true });
  return { folder };
}

const sessions = new Map();

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    options: [{ name: 'folder', description: 'Where the files are, from the folder of the project' }],
    actions: Object.entries(actions).map(([name, { kind, description }]) => ({ name, kind, description })),
  }),

  // A session is what one test uses. The number of the request will do as its name.
  open({ id, params }) {
    sessions.set(id, begin(params.directory, params.options ?? {}));
    return id;
  },

  call({ session, action, params }) {
    if (!Object.hasOwn(actions, action)) throw failure('unsupported', `unsupported action ${action}`);
    return actions[action].run(sessions.get(session), params.args, params);
  },

  close: ({ session }) => void sessions.delete(session),
};

const failure = (code, message) => Object.assign(new Error(message), { code });
const send = message => process.stdout.write(JSON.stringify(message) + '\n');

// Tests that run at once share this program, so none waits for the answer to another.
async function answer({ id, method, ...request }) {
  try {
    send({ id, result: (await methods[method]?.({ id, ...request })) ?? null });
  } catch (error) {
    send({ id, error: { code: ['timeout', 'unsupported'].includes(error.code) ? error.code : 'invalid', message: error.message } });
  }
}

for await (const line of createInterface({ input: process.stdin })) {
  const request = JSON.parse(line);
  if (request.method === 'shutdown') break;
  answer(request);
}
