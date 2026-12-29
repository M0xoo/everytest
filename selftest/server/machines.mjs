// Pretends to have machines. It writes down in `machines.log` what it was told, and in `on.json` which of them are on.
// Each is a folder of this computer, which is the home of what runs on it.
import { spawn, spawnSync } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

let folder, options;
let last = 1;
/** What runs over a connection, by its session. */
const programs = new Map();
const machines = new Map();
const file = name => join(folder, name);
const on = () => (existsSync(file('on.json')) ? JSON.parse(readFileSync(file('on.json'), 'utf8')) : []);

const say = message => process.stdout.write(`${JSON.stringify(message)}\n`);

/** Where a machine is, also after this program was started again. The way there has to be short, for the sockets in it. */
function home(name) {
  const known = file(`${name}.home`);
  if (!existsSync(known)) writeFileSync(known, mkdtempSync('/tmp/em-'));
  return readFileSync(known, 'utf8');
}

function connect(session, name, command) {
  const at = home(name);
  mkdirSync(join(at, '.cache'), { recursive: true });
  const env = { PATH: process.env.PATH, HOME: at, XDG_CACHE_HOME: join(at, '.cache'), XDG_CONFIG_HOME: join(at, '.config') };
  const program = spawn('sh', ['-c', command], { cwd: at, env });
  programs.set(session, program);
  program.stdout.on('data', data => say({ session, event: 'data', data: { data: data.toString('base64') } }));
  program.stderr.on('data', data => say({ session, event: 'said', data: { text: String(data) } }));
  program.stdin.on('error', () => {});
  program.on('close', code => say({ session, event: 'ended', data: { code } }));
  return null;
}

const connection = {
  start: ({ command }, session) => connect(session, machines.get(session), command),
  write({ data }, session) {
    programs.get(session).stdin.write(Buffer.from(data, 'base64'));
    return null;
  },
};

const actions = {
  offer: () => ({ processors: 2, memory: 4, start: options.start ?? 0, minute: options.minute ?? 0 }),
  start({ name, minutes }) {
    if (existsSync(file('broken'))) throw new Error('there are no machines today');
    appendFileSync(file('machines.log'), `start ${name} ${minutes}\n`);
    writeFileSync(file('on.json'), JSON.stringify([...on(), name]));
    return null;
  },
  stop({ name }) {
    if (!on().includes(name)) return {};
    // Whatever runs there, runs from there.
    spawnSync('pkill', ['-9', '-f', home(name)]);
    appendFileSync(file('machines.log'), `stop ${name}\n`);
    writeFileSync(file('on.json'), JSON.stringify(on().filter(known => known !== name)));
    return options.cost === undefined ? {} : { cost: options.cost };
  },
  list: on,
};

const methods = {
  hello: () => ({ name: 'machines', version: '1.0.0', protocol: 1, kinds: ['machines', 'connection'], actions: [] }),
  open({ directory, options: given }) {
    if (given.machine) {
      if (!on().includes(given.machine)) throw Object.assign(new Error('there is no such machine'), { code: 'invalid' });
      machines.set(++last, given.machine);
      return last;
    }
    [folder, options] = [directory, given];
    return 1;
  },
  call: (params, action, session) => (machines.has(session) ? connection : actions)[action](params, session),
  close(_, __, session) {
    programs.get(session)?.kill();
    return null;
  },
};

for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, action, params, session } = JSON.parse(line);
  let answer;
  try {
    answer = { id, result: methods[method](params, action, session) };
  } catch (error) {
    answer = { id, error: { code: error.code === 'invalid' ? 'invalid' : 'internal', message: error.message } };
  }
  say(answer);
}
