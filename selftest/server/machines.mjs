// Pretends to have machines. It writes down in `machines.log` what it was told, and has a file in `on/<owner>` for each that is on.
import { appendFileSync, existsSync, mkdirSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

let folder, options;
const file = (...name) => join(folder, ...name);

class Never extends Error {}

const actions = {
  offer: () => ({ processors: 2, memory: 4, start: options.start ?? 0, minute: options.minute ?? 0 }),
  async start({ owner, name, minutes, wants: { region, ...others } }) {
    if (existsSync(file('broken'))) throw new Error('there are no machines today');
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
      appendFileSync(file('machines.log'), `start ${name} ${minutes}\n`);
      if (options.slow) return { is_on: false };
    }
    return { is_on: true };
  },
  stop({ owner, name }) {
    if (!existsSync(file('on', owner, name))) return {};
    appendFileSync(file('machines.log'), `stop ${name}\n`);
    rmSync(file('on', owner, name), { force: true });
    return options.cost === undefined ? {} : { cost: options.cost };
  },
  list: ({ owner }) => (existsSync(file('on', owner)) ? readdirSync(file('on', owner)) : []),
};

const methods = {
  hello: () => ({ name: 'machines', version: '1.0.0', protocol: 1, kinds: ['machines'], actions: [] }),
  open({ directory, options: given }) {
    [folder, options] = [given.place ?? directory, given];
    return 1;
  },
  call: (params, action) => actions[action](params),
  close: () => null,
};

async function answer(line) {
  const { id, method, action, params } = JSON.parse(line);
  let said;
  try {
    said = { id, result: await methods[method](params, action) };
  } catch (error) {
    said = { id, error: { code: error instanceof Never ? 'invalid' : 'internal', message: error.message } };
  }
  process.stdout.write(`${JSON.stringify(said)}\n`);
}

for await (const line of createInterface({ input: process.stdin })) answer(line);
