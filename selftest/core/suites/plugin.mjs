// A plugin that does something wrong when it is told to. PLUGIN_IS says what it does from the start.
import { createInterface } from 'node:readline';

const say = (message) => process.stdout.write(`${JSON.stringify(message)}\n`);
const { PLUGIN_IS } = process.env;
const actions = ['greet', 'die', 'hang', 'babble', 'answerSomebodyElse', 'refuse'].map((name) => ({ name, description: name, kind: 'act' }));
// It was written for an EveryTest that has more than this one.
if (PLUGIN_IS === 'ahead') {
  actions.push({ name: 'wait', description: 'wait', kind: 'act', since: 7 }, { name: 'stream', description: 'stream', kind: 'stream' });
}
const protocol = { newer: 99, ancient: 0 }[PLUGIN_IS] ?? 1;

createInterface({ input: process.stdin }).on('line', (line) => {
  const { id, method, action } = JSON.parse(line);
  if (PLUGIN_IS === 'silent') return;
  if (method === 'hello') return say({ id, result: { name: 'odd', version: '1', protocol, kinds: PLUGIN_IS === 'ahead' ? ['later'] : [], actions } });
  if (method === 'open') {
    if (PLUGIN_IS === 'ahead') say({ event: 'later', session: 1, data: { new: true } });
    return say({ id, result: 1 });
  }
  if (method === 'shutdown') process.exit(0);
  if (action === 'greet') return say({ id, result: 'hello' });
  if (action === 'wait') return say({ id, error: { code: 'busy', message: 'come back later', after: 5 } });
  if (action === 'die') process.exit(3);
  if (action === 'hang') return;
  if (action === 'babble') return process.stdout.write('Segmentation fault\n');
  if (action === 'answerSomebodyElse') return say({ id: 4242, result: 'hello' });
  if (action === 'refuse') return say({ id, error: { code: 'invalid', message: 'there is no such row' } });
  say({ id, result: null });
});
