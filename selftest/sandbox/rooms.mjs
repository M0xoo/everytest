// A plugin for sandboxes, as somebody else would write it, to see what EveryTest asks of one. Its "machines" are folders on
// this computer, so it keeps nothing apart. The one that is kept is gone on with itself, not a copy of it.
import { execFileSync, spawn } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, watchFile, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as sleep } from 'node:timers/promises';

const rooms = new Map();
const opened = [];
const send = message => process.stdout.write(JSON.stringify(message) + '\n');
const failure = (code, message) => Object.assign(new Error(message), { code });

const methods = {
  hello: () => ({ name: 'rooms', version: '1.0.0', protocol: 1, kinds: process.env.ROOMS_KINDS?.split(',') ?? ['connection', 'sandbox'] }),

  open({ id, params: { options } }) {
    const { folder, from, without } = options;
    const asked = text => appendFileSync(join(folder, 'asked'), `${text}\n`);
    asked(from ? 'open from' : 'open');
    if (without === 'virtualization') throw failure('invalid', 'this computer offers no virtualization');
    const kept = join(folder, `kept-${from}`);
    if (from && !existsSync(kept)) throw failure('invalid', `nothing is kept as ${from}`);
    const home = from ? readFileSync(kept, 'utf8') : join(folder, `room-${process.pid}-${id}`);
    mkdirSync(home, { recursive: true });
    rooms.set(id, { ...options, home, asked });
    opened.push(rooms.get(id));
    return id;
  },

  call({ session, action, params }) {
    const room = rooms.get(session);
    if (!room) throw failure('closed', `session ${session} is closed`);
    if (action === 'start') return start(session, room, params.command);
    if (action === 'write') return new Promise(done => room.child.stdin.write(Buffer.from(params.data, 'base64'), () => done()));
    if (action === 'check') {
      if (room.without === 'kvm') throw failure('invalid', 'you may not use /dev/kvm');
      return;
    }
    if (action === 'keep' && room.without !== 'keep') {
      room.asked('keep');
      empty(room);
      return writeFileSync(join(room.folder, `kept-${params.name}`), room.home);
    }
    throw failure('unsupported', `unsupported action ${action}`);
  },

  async close({ session }) {
    const room = rooms.get(session);
    rooms.delete(session);
    if (!room) return;
    empty(room);
    await sleep(500);
    room.asked('closed');
  },
};

const environment = ({ home }) => ({ HOME: home, PATH: process.env.PATH, EVERYTEST_NODE: process.execPath });

async function start(session, room, command) {
  if (room.without === 'haste') {
    room.asked('start');
    await sleep(2000);
  }
  if (room.without === 'speed' && !room.from) {
    for (let part = 1; part <= 7; part++) {
      send({ event: 'said', session, data: { text: `Downloading part ${part}` } });
      await sleep(5000);
    }
  }
  const child = (room.child = spawn('/bin/sh', ['-c', command], { env: environment(room) }));
  const tell = (event, data) => send({ event, session, data });
  child.stdout.on('data', bytes => tell('data', { data: bytes.toString('base64') }));
  child.stderr.on('data', text => tell('said', { text: String(text) }));
  child.stdin.on('error', () => {});
  child.on('close', code => tell('ended', room.over ? { lost: 'it reached its limit' } : { code }));
  watchFile(join(room.folder, 'over'), { interval: 100 }, () => {
    // It is called once for a file that is not there, too.
    if (!existsSync(join(room.folder, 'over'))) return;
    room.over = true;
    empty(room);
  });
}

/** Ends all that runs there. */
function empty(room) {
  room.child?.kill();
  const builds = join(room.home, '.cache/everytest/builds');
  for (const build of existsSync(builds) ? readdirSync(builds) : []) {
    execFileSync(join(builds, build, 'everytest'), ['stop', '--all'], { env: environment(room), stdio: 'ignore' });
  }
}

for await (const line of createInterface({ input: process.stdin })) {
  const request = JSON.parse(line);
  if (request.method === 'shutdown') break;
  Promise.resolve()
    .then(() => methods[request.method]?.(request))
    .then(
      result => send({ id: request.id, result: result ?? null }),
      error => send({ id: request.id, error: { code: error.code ?? 'internal', message: error.message } }),
    );
}
for (const { without, asked } of opened) if (without === 'haste') asked('cleaned up');
process.exit();
