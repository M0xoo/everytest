// Machines for the runs of a server: starts them, stops them, and is the way to each.
// EveryTest writes a request per line to stdin, and reads answers and events from stdout, all in JSON.
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { constants } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

// This is the part to change. As it is, every "machine" is this computer, and a file says until when it is on.
// `place` is the folder that server.yml names. What is on has to be known there, as this program can be started again.
const offer = () => ({ processors: 2, memory: 4, start: 0, minute: 0 });

function start(place, { owner, name, seconds, wants }) {
  const [wish] = Object.keys(wants);
  if (wish) throw failure('invalid', `nobody can choose the ${wish} here`);
  mkdirSync(join(place, owner), { recursive: true });
  // It is asked for until it is on, so it may be there already.
  if (!isOn(place, owner, name)) writeFileSync(join(place, owner, name), String(Date.now() + seconds * 1000));
  return { is_on: true };
}

function stop(place, { owner, name }) {
  if (!existsSync(join(place, owner, name))) return {};
  rmSync(join(place, owner, name));
  for (const program of programs.values()) if (program.machine === name) program.child?.kill();
  return { cost: 0 };
}

const list = (place, { owner }) => (existsSync(join(place, owner)) ? readdirSync(join(place, owner)) : []).filter(name => isOn(place, owner, name));

function connect(place, machine, command) {
  if (!readdirSync(place).some(owner => isOn(place, owner, machine))) throw failure('closed', `${machine} is not on`);
  return process.platform === 'win32' ? spawn(command, { shell: true }) : spawn('/bin/sh', ['-c', command]);
}

function isOn(place, owner, name) {
  const file = join(place, owner, name);
  return existsSync(file) && Number(readFileSync(file, 'utf8')) > Date.now();
}

const places = new Map();
const programs = new Map();
const send = message => process.stdout.write(JSON.stringify(message) + '\n');

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['machines', 'connection'],
    options: [
      { name: 'folder', description: 'Where it keeps which machines are on' },
      { name: 'machine', description: 'The machine to connect to, which the server fills in' },
    ],
  }),

  // With a `machine`, a session is one program on it. Without, it is the place that has the machines.
  open({ id, params: { directory, options } }) {
    const place = resolve(directory, options.folder ?? 'machines');
    mkdirSync(place, { recursive: true });
    if (options.machine) programs.set(id, { place, machine: options.machine });
    else places.set(id, place);
    return id;
  },

  call({ session, action, params }) {
    const [place, program] = [places.get(session), programs.get(session)];
    if (!place && !program) throw failure('closed', `session ${session} is closed`);
    if (place && action === 'offer') return offer();
    if (place && action === 'start') return start(place, params);
    if (place && action === 'stop') return stop(place, params);
    if (place && action === 'list') return list(place, params);
    if (program && action === 'start') return run(session, program, params.command);
    if (program && action === 'write') return write(program, Buffer.from(params.data, 'base64'));
    throw failure('unsupported', `unsupported action ${action}`);
  },

  close({ session }) {
    programs.get(session)?.child?.kill();
    programs.delete(session);
    places.delete(session);
  },
};

function run(session, program, command) {
  const child = (program.child = connect(program.place, program.machine, command));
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
process.exit();
