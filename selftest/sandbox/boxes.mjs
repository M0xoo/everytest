// A plugin for sandboxes that does all that EveryTest asks of one, with folders of this computer as machines, and each
// `fault` that `everytest plugin check` has to find. With STAYS set, it says that what is in a box is there the next time.
import { execFileSync, spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

const { STAYS } = process.env;
const boxes = new Map();
const send = message => process.stdout.write(JSON.stringify(message) + '\n');
const failure = (code, message) => Object.assign(new Error(message), { code });

/** The first place that nobody has, so that one from a kept box is where that was. */
function free(folder, fault) {
  mkdirSync(folder, { recursive: true });
  for (let number = fault === 'moves' ? process.pid : 1; ; number++) {
    const home = join(folder, `box-${number}`);
    try {
      mkdirSync(home);
      return home;
    } catch (error) {
      if (error.code !== 'EEXIST') throw error;
    }
  }
}

/** What `reach` answers: the right way, one to nothing, one for a port that nobody asked for, and none. */
const places = {
  near: port => ({ [port]: `127.0.0.1:${port}` }),
  astray: port => ({ [port]: '127.0.0.1:1' }),
  unasked: () => ({ 1: '127.0.0.1:1' }),
  far: () => ({}),
};

const methods = {
  hello: () => ({
    name: 'boxes',
    version: '1.0.0',
    protocol: 1,
    kinds: ['connection', 'sandbox', ...(STAYS ? ['stays'] : [])],
    options: ['folder', 'fault', 'from'].map(name => ({ name })),
    about: STAYS ? 'a box of ours that stays.' : '',
  }),

  open({ id, params: { options } }) {
    const { folder, from, fault } = options;
    const kept = join(folder, `kept-${from}`);
    if (from && !existsSync(kept) && fault !== 'pretends') throw failure('invalid', `nothing is kept as ${from}`);
    const isNew = !STAYS && !['shared', 'old'].includes(fault);
    const home = from && fault === 'linked' ? kept : isNew || fault === 'gone' ? free(folder, fault) : join(folder, 'box');
    mkdirSync(home, { recursive: true });
    if (from && existsSync(kept) && !['linked', 'forgets'].includes(fault)) cpSync(kept, home, { recursive: true });
    boxes.set(id, { ...options, home, isNew: isNew && home !== kept });
    return id;
  },

  call({ session, action, params }) {
    const box = boxes.get(session);
    if (!box) throw failure('closed', `session ${session} is closed`);
    if (action === 'start') return start(session, box, params);
    if (action === 'write') return new Promise(done => box.child.stdin.write(Buffer.from(params.data, 'base64'), () => done()));
    if (action === 'check' && box.fault === 'unable') throw failure('invalid', 'the boxes are used up');
    if (action === 'check') return;
    if (action === 'keep' && box.fault !== 'keepless') {
      empty(box);
      return cpSync(box.home, join(box.folder, `kept-${params.name}`), { recursive: true });
    }
    if (action === 'reach' && places[box.fault]) return { places: places[box.fault](params.ports[0]) };
    throw failure('unsupported', `unsupported action ${action}`);
  },

  close({ session }) {
    const box = boxes.get(session);
    boxes.delete(session);
    if (!box) return;
    if (box.fault === 'orphans') return void box.child?.stdin.end();
    empty(box);
    if (box.isNew) rmSync(box.home, { recursive: true, force: true });
  },
};

function start(session, box, { command, here }) {
  const tell = (event, data) => send({ event, session, data });
  const env = { HOME: box.home, PATH: process.env.PATH, EVERYTEST_NODE: process.execPath };
  const [program, ...given] = here ?? ['/bin/sh', '-c', box.fault === 'closed' ? command.replaceAll('/tmp/', '/nowhere/') : command];
  const child = (box.child = spawn(program, given, { env, detached: ['orphans', 'detached'].includes(box.fault) }));
  child.stdout.on('data', bytes => tell('data', { data: bytes.toString('base64') }));
  child.stderr.on('data', text => tell('said', { text: String(text) }));
  child.stdin.on('error', () => {});
  child.on('close', (code, signal) => tell('ended', { code: code ?? (signal === 'SIGKILL' ? 137 : 1) }));
}

/** Ends all that runs there. In one that stays, whoever hears that nobody is there any more ends by itself. */
function empty({ child }) {
  if (!child) return;
  if (STAYS) return void child.stdin.end();
  const all = execFileSync('ps', ['-axo', 'pid=,ppid='], { encoding: 'utf8' }).trim().split('\n').map(line => line.trim().split(/\s+/).map(Number));
  const found = [child.pid];
  for (const parent of found) found.push(...all.filter(([, of]) => of === parent).map(([id]) => id));
  for (const id of found) {
    try {
      process.kill(id, 'SIGKILL');
    } catch {}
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
for (const box of boxes.values()) empty(box);
process.exit();
