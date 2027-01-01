// A connection for EveryTest: starts a program on another machine and passes bytes both ways.
// EveryTest writes a request per line to stdin, and reads answers and events from stdout, all in JSON.
import { spawn } from 'node:child_process';
import { constants } from 'node:os';
import { createInterface } from 'node:readline';

// This is the part to change. As it is, the "other machine" is this computer: the command goes to a shell here.
// `options` is what `connection` has in machines.yml, such as { host: 'build-box' }.
function connect(options, command) {
  // For example: return spawn('tailscale', ['ssh', options.host, command]);
  return process.platform === 'win32' ? spawn(command, { shell: true }) : spawn('/bin/sh', ['-c', command]);
}

const programs = new Map();
const send = message => process.stdout.write(JSON.stringify(message) + '\n');

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['connection'],
    options: [{ name: 'host', description: 'The machine' }],
  }),

  // A session is one program on the machine. The number of the request will do as its name.
  open({ id, params }) {
    programs.set(id, { options: params.options });
    return id;
  },

  call({ session, action, params }) {
    const program = programs.get(session);
    if (!program) throw failure('closed', `session ${session} is closed`);
    if (action === 'start') return start(session, program, params.command);
    if (action === 'write') return write(program, Buffer.from(params.data, 'base64'));
    throw failure('unsupported', `unsupported action ${action}`);
  },

  close({ session }) {
    programs.get(session)?.child?.kill();
    programs.delete(session);
  },
};

function start(session, program, command) {
  const child = (program.child = connect(program.options, command));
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
