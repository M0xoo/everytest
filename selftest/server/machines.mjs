// Pretends to have machines. It writes down in `machines.log` what it was told, and has a file in `on/<owner>` for each that is on.
// Each is a folder of this computer, which is the home of what runs on it.
import { spawn, spawnSync } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

let folder, options;
const file = (...name) => join(folder, ...name);

class Never extends Error {}
let last = 1;
/** What runs over a connection, by its session. */
const programs = new Map();
const machines = new Map();
const isOn = name => existsSync(file('on')) && readdirSync(file('on')).some(owner => existsSync(file('on', owner, name)));

const say = message => process.stdout.write(`${JSON.stringify(message)}\n`);

/** Where a machine is, also after this program was started again. The way there has to be short, for the sockets in it. */
export function home(folder, name) {
  const known = join(folder, `${name}.home`);
  if (!existsSync(known)) writeFileSync(known, mkdtempSync('/tmp/em-'));
  return readFileSync(known, 'utf8');
}

/** Runs `command` on a machine. */
export function begin(folder, name, command) {
  const at = home(folder, name);
  mkdirSync(join(at, '.cache'), { recursive: true });
  const env = { PATH: process.env.PATH, HOME: at, XDG_CACHE_HOME: join(at, '.cache'), XDG_CONFIG_HOME: join(at, '.config') };
  return spawn('sh', ['-c', command], { cwd: at, env });
}

function connect(session, name, command) {
  const program = begin(folder, name, command);
  programs.set(session, program);
  let isMute = false;
  program.stdout.on('data', data => {
    // From the first word of a run on, nothing comes back over this connection.
    if (existsSync(file('mute')) && data.includes('{"reply":')) isMute = true;
    if (!isMute) say({ session, event: 'data', data: { data: data.toString('base64') } });
  });
  program.stderr.on('data', data => say({ session, event: 'said', data: { text: String(data) } }));
  program.stdin.on('error', () => {});
  program.on('close', code => say({ session, event: 'ended', data: { code } }));
  return null;
}

const connection = {
  start({ command }, session) {
    if (existsSync(file('cut-off'))) throw new Error(`nothing answers to ${options.token}`);
    return connect(session, machines.get(session), command);
  },
  write({ data }, session) {
    programs.get(session).stdin.write(Buffer.from(data, 'base64'));
    return null;
  },
};

const actions = {
  offer: () => ({ processors: 2, memory: 4, start: options.start ?? 0, minute: options.minute ?? 0, least: options.least ?? 60 }),
  async start({ owner, name, seconds, wants: { region, ...others } }) {
    if (existsSync(file('broken'))) throw new Error('there are no machines today');
    if (existsSync(file('taken'))) return { is_on: false, why: 'other runs have them' };
    const [unknown] = Object.keys(others);
    if (unknown) throw new Never(`nobody can choose the ${unknown} here`);
    if (region && region !== 'north') throw new Never(`there is no region ${region}`);
    if (existsSync(file('stuck'))) {
      renameSync(file('stuck'), file('was-stuck'));
      await new Promise(() => {});
    }
    mkdirSync(file('on', owner), { recursive: true });
    if (!existsSync(file('on', owner, name))) {
      writeFileSync(file('on', owner, name), '');
      appendFileSync(file('machines.log'), `start ${name} ${seconds / 60}\n`);
      if (options.slow) return { is_on: false };
    }
    if (existsSync(file('starts-slowly')) && Date.now() - statSync(file('on', owner, name)).mtimeMs < 200) return { is_on: false };
    return { is_on: true };
  },
  stop({ owner, name }) {
    if (existsSync(file('no-stop'))) throw new Error('nobody answers');
    if (!existsSync(file('on', owner, name))) return {};
    // Whatever runs there, runs from there.
    if (existsSync(file(`${name}.home`))) spawnSync('pkill', ['-9', '-f', home(folder, name)]);
    appendFileSync(file('machines.log'), `stop ${name}\n`);
    rmSync(file('on', owner, name), { force: true });
    return options.cost === undefined ? {} : { cost: options.cost };
  },
  /** Only where door.mjs is. */
  reach({ name }) {
    if (!existsSync(file('door.json'))) throw Object.assign(new Error('nobody gets there alone'), { code: 'unsupported' });
    const { url, token } = JSON.parse(readFileSync(file('door.json'), 'utf8'));
    return { url: `${url}/${name}`, headers: { 'x-aws-proxy-auth': token } };
  },
  list({ owner }) {
    appendFileSync(file('looks.log'), 'look\n');
    return existsSync(file('on', owner)) ? readdirSync(file('on', owner)) : [];
  },
};

const methods = {
  hello: () => ({ name: 'machines', version: '1.0.0', protocol: 1, kinds: ['machines', 'connection'], actions: [] }),
  open({ directory, options: given }) {
    if (!given.machine) {
      [folder, options] = [given.place ?? directory, given];
      return 1;
    }
    const { machine, ...others } = given;
    if (JSON.stringify(others) !== JSON.stringify(options)) throw new Never('the way to a machine has to get the options of server.yml');
    if (!isOn(given.machine)) throw new Never('there is no such machine');
    machines.set(++last, given.machine);
    return last;
  },
  call: (params, action, session) => (machines.has(session) ? connection : actions)[action](params, session),
  close(_, __, session) {
    programs.get(session)?.kill();
    return null;
  },
};

async function answer(line) {
  const { id, method, action, params, session } = JSON.parse(line);
  try {
    say({ id, result: await methods[method](params, action, session) });
  } catch (error) {
    say({ id, error: { code: error.code === 'unsupported' ? error.code : error instanceof Never ? 'invalid' : 'internal', message: error.message } });
  }
}

if (process.argv[1] === import.meta.filename) for await (const line of createInterface({ input: process.stdin })) answer(line);
