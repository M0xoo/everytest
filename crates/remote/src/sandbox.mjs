// Machines for runs with an everytest.yml: a new one for each session, and nothing is left of it afterwards.
// EveryTest writes a request per line to stdin, and reads answers and events from stdout, all in JSON.
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, renameSync, rmSync } from 'node:fs';
import { constants } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

// This is the part to change. As it is, a "machine" is a folder of this computer, which programs see as their home. So it
// protects nothing: they can still read your other files. `place` is the folder that has all of them.
function check() {
  if (process.platform === 'win32') throw failure('invalid', 'these machines need a shell like that of Linux or macOS');
}

// `from` is the name of a machine that was kept, or nothing for one that is empty.
function create(place, from) {
  const kept = join(place, 'kept', String(from));
  if (from && !existsSync(kept)) throw failure('invalid', `there is no machine ${from} any more`);
  mkdirSync(place, { recursive: true });
  // The first number that no other machine has: what a setup made is good only under the same path.
  let machine;
  for (let number = 1; !machine; number++) machine = take(join(place, `m-${number}`));
  if (from) cpSync(kept, machine, { recursive: true, verbatimSymlinks: true });
  return machine;
}

function take(folder) {
  try {
    mkdirSync(folder);
    return folder;
  } catch (error) {
    if (error.code !== 'EEXIST') throw error;
  }
}

function connect(machine, command) {
  const env = { HOME: machine, PATH: process.env.PATH, EVERYTEST_NODE: process.execPath };
  return spawn('/bin/sh', ['-c', command], { env });
}

function keep(place, machine, name) {
  const kept = join(place, 'kept', name);
  mkdirSync(join(place, 'kept'), { recursive: true });
  rmSync(kept, { recursive: true, force: true });
  renameSync(machine, kept);
}

const remove = machine => rmSync(machine, { recursive: true, force: true, maxRetries: 5 });

// A real machine takes its programs with it when it ends. Here each one that `child` started has to be found.
function end(child) {
  const listed = spawnSync('ps', ['-axo', 'pid=,ppid='], { encoding: 'utf8' }).stdout.trim().split('\n');
  const all = listed.map(line => line.trim().split(/\s+/).map(Number));
  const found = [child.pid];
  for (const parent of found) found.push(...all.filter(([, of]) => of === parent).map(([id]) => id));
  for (const id of found) {
    try {
      process.kill(id, 'SIGKILL');
    } catch {
      // It ended by itself.
    }
  }
}

const sessions = new Map();
const send = message => process.stdout.write(JSON.stringify(message) + '\n');

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['connection', 'sandbox'],
    about: 'a folder of this computer, which protects nothing',
    options: [
      { name: 'folder', description: 'Where the machines are' },
      { name: 'from', description: 'The kept machine to begin as, which EveryTest fills in' },
    ],
  }),

  // Each session is a machine of its own. It is made for the first program, as `check` needs none.
  open({ id, params: { directory, options } }) {
    sessions.set(id, { place: resolve(directory, options.folder ?? 'machines'), from: options.from });
    return id;
  },

  call({ session, action, params }) {
    const own = sessions.get(session);
    if (!own) throw failure('closed', `session ${session} is closed`);
    if (action === 'check') return check();
    if (action === 'start') return start(session, own, params.command);
    if (action === 'write') return write(own, Buffer.from(params.data, 'base64'));
    if (action === 'keep') {
      if (own.child) end(own.child);
      keep(own.place, own.machine, params.name);
      own.machine = undefined;
      return;
    }
    throw failure('unsupported', `unsupported action ${action}`);
  },

  // Answered when nothing of the machine is left.
  close({ session }) {
    const own = sessions.get(session);
    sessions.delete(session);
    if (own?.child) end(own.child);
    if (own?.machine) remove(own.machine);
  },
};

function start(session, own, command) {
  check();
  own.machine ??= create(own.place, own.from);
  const child = (own.child = connect(own.machine, command));
  const tell = (event, data) => send({ event, session, data });
  child.stdout.on('data', bytes => tell('data', { data: bytes.toString('base64') }));
  child.stderr.on('data', text => tell('said', { text: String(text) }));
  // Without a listener, writing to a program that is gone would end this one.
  child.stdin.on('error', () => {});
  child.on('error', error => tell('ended', { lost: error.message }));
  // `close` comes after the last data, and `exit` might not.
  child.on('close', (code, signal) => tell('ended', { code: code ?? 128 + constants.signals[signal] }));
}

// Answers once there is room for more, so that a slow connection is not flooded.
function write({ child }, bytes) {
  return new Promise((resolve, reject) => {
    child.stdin.write(bytes, error => (error ? reject(failure('closed', error.message)) : resolve()));
  });
}

const failure = (code, message) => Object.assign(new Error(message), { code });

for await (const line of createInterface({ input: process.stdin })) {
  const request = JSON.parse(line);
  if (request.method === 'shutdown') break;
  // Not waited for: a program that is slow must not hold up the others.
  Promise.resolve()
    .then(() => methods[request.method]?.(request))
    .then(
      result => send({ id: request.id, result: result ?? null }),
      error => send({ id: request.id, error: { code: error.code ?? 'internal', message: error.message } }),
    );
}
for (const { child, machine } of sessions.values()) {
  if (child) end(child);
  if (machine) remove(machine);
}
process.exit();
