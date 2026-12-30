// A plugin for EveryTest: keeps the pictures and other files of `everytest server`, here in a folder.
// EveryTest writes a request per line to stdin, and reads an answer to each from stdout, all in JSON.
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

// This is the part to change: where the files are. The names look like paths and come from outside, so what the files are called
// here comes from us: no name leads out of the folder, or is too long.
const place = (folder, name) => join(folder, `${createHash('sha256').update(name).digest('hex')}.json`);
const read = file => JSON.parse(readFileSync(file, 'utf8'));

const actions = {
  keep(folder, { name, bytes, expires }) {
    mkdirSync(folder, { recursive: true, mode: 0o700 });
    writeFileSync(`${place(folder, name)}.new`, JSON.stringify({ name, bytes, expires }), { mode: 0o600 });
    renameSync(`${place(folder, name)}.new`, place(folder, name));
    return null;
  },

  fetch(folder, { name }) {
    try {
      const { bytes, expires } = read(place(folder, name));
      return expires && expires <= Date.now() / 1000 ? null : bytes;
    } catch (error) {
      if (error.code === 'ENOENT') return null;
      throw error;
    }
  },

  drop(folder, { prefix }) {
    mkdirSync(folder, { recursive: true, mode: 0o700 });
    for (const file of readdirSync(folder).filter(file => file.endsWith('.json'))) {
      const { name } = read(join(folder, file));
      if (name.startsWith(prefix)) rmSync(join(folder, file), { force: true });
    }
    return null;
  },
};

const folders = new Map();

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['files'],
    options: [{ name: 'folder', description: 'Where the files are, from the folder of server.yml' }],
    actions: [
      { name: 'keep', description: 'Keeps a file' },
      { name: 'fetch', kind: 'read', description: 'What is in a file' },
      { name: 'drop', description: 'Removes the files whose names begin alike' },
    ],
  }),

  open({ id, params: { directory, options } }) {
    folders.set(id, resolve(directory, options.folder ?? 'files'));
    return id;
  },

  call({ session, action, params }) {
    if (!Object.hasOwn(actions, action)) throw failure('unsupported', `unsupported action ${action}`);
    return actions[action](folders.get(session), params);
  },

  close: ({ session }) => void folders.delete(session),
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
