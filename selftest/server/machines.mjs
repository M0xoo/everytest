// Pretends to have machines. It writes down in `machines.log` what it was told, and in `on.json` which of them are on.
import { appendFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

let folder, options;
const file = name => join(folder, name);
const on = () => (existsSync(file('on.json')) ? JSON.parse(readFileSync(file('on.json'), 'utf8')) : []);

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
    appendFileSync(file('machines.log'), `stop ${name}\n`);
    writeFileSync(file('on.json'), JSON.stringify(on().filter(known => known !== name)));
    return options.cost === undefined ? {} : { cost: options.cost };
  },
  list: on,
};

const methods = {
  hello: () => ({ name: 'machines', version: '1.0.0', protocol: 1, kinds: ['machines'], actions: [] }),
  open({ directory, options: given }) {
    [folder, options] = [directory, given];
    return 1;
  },
  call: (params, action) => actions[action](params),
  close: () => null,
};

for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, action, params } = JSON.parse(line);
  let answer;
  try {
    answer = { id, result: methods[method](params, action) };
  } catch (error) {
    answer = { id, error: { code: 'internal', message: error.message } };
  }
  process.stdout.write(`${JSON.stringify(answer)}\n`);
}
