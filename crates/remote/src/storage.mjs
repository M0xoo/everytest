// A plugin for EveryTest: keeps what `everytest server` knows, here in a JSON file.
// EveryTest writes a request per line to stdin, and reads an answer to each from stdout, all in JSON.
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

// This is the part to change: where the entries are. Only one server at a time can use a file like this. A database can
// serve more of them, if it does the comparison and the changes of `write` in one transaction.
function read(file) {
  try {
    return JSON.parse(readFileSync(file, 'utf8'));
  } catch (error) {
    if (error.code === 'ENOENT') return { last: 0, entries: {}, files: {} };
    throw error;
  }
}

function keep(file, all) {
  writeFileSync(`${file}.new`, JSON.stringify(all), { mode: 0o600 });
  renameSync(`${file}.new`, file);
}

const isThere = entry => entry !== undefined && !(entry.expires <= Date.now() / 1000);
const shown = (key, { value, version }) => ({ key, value, version });
const byBytes = (a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b));

const actions = {
  read(file, { key }) {
    const entry = read(file).entries[key];
    return isThere(entry) ? shown(key, entry) : null;
  },

  // Only what is in this group itself. What `group/more/name` stands for is in another one.
  list(file, { group, after, limit }) {
    const { entries } = read(file);
    const nameOf = key => key.slice(group.length + 1);
    const keys = Object.keys(entries).filter(key => key.startsWith(`${group}/`) && !nameOf(key).includes('/') && isThere(entries[key]));
    const rest = after == null ? keys : keys.filter(key => byBytes(nameOf(key), after) > 0);
    return rest.sort(byBytes).slice(0, limit).map(key => shown(key, entries[key]));
  },

  // All of the changes or none.
  write(file, { changes }) {
    const all = read(file);
    const versionOf = key => (isThere(all.entries[key]) ? all.entries[key].version : null);
    if (changes.some(({ key, version }) => versionOf(key) !== (version ?? null))) return false;
    for (const { key, value, expires } of changes) {
      if (value == null) delete all.entries[key];
      else all.entries[key] = { value, version: ++all.last, expires: expires ?? undefined };
    }
    keep(file, all);
    return true;
  },

  // Files lie in a folder of their own. What they are called there comes from us, so that no name leads out of it.
  keep(file, { name, bytes, expires }) {
    const all = read(file);
    mkdirSync(`${file}.files`, { recursive: true, mode: 0o700 });
    writeFileSync(place(file, name), Buffer.from(bytes, 'base64'), { mode: 0o600 });
    all.files[name] = { expires: expires ?? undefined };
    keep(file, all);
    return null;
  },

  fetch(file, { name }) {
    return isThere(read(file).files[name]) ? readFileSync(place(file, name)).toString('base64') : null;
  },

  drop(file, { prefix }) {
    const all = read(file);
    for (const name of Object.keys(all.files).filter(name => name.startsWith(prefix))) {
      rmSync(place(file, name), { force: true });
      delete all.files[name];
    }
    keep(file, all);
    return null;
  },
};

const place = (file, name) => join(`${file}.files`, createHash('sha256').update(name).digest('hex'));

const files = new Map();

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['storage', 'files'],
    options: [{ name: 'file', description: 'The JSON file with everything, from the folder of server.yml' }],
    actions: [
      { name: 'read', kind: 'read', description: 'An entry' },
      { name: 'list', kind: 'read', description: 'The entries of a group' },
      { name: 'write', description: 'Changes entries, all or none' },
      { name: 'keep', description: 'Keeps a file' },
      { name: 'fetch', kind: 'read', description: 'What is in a file' },
      { name: 'drop', description: 'Removes the files whose names begin alike' },
    ],
  }),

  open({ id, params: { directory, options } }) {
    files.set(id, resolve(directory, options.file ?? 'everytest.json'));
    return id;
  },

  call({ session, action, params }) {
    if (!Object.hasOwn(actions, action)) throw failure('unsupported', `unsupported action ${action}`);
    return actions[action](files.get(session), params);
  },

  close: ({ session }) => void files.delete(session),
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
