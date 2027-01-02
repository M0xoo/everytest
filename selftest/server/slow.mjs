// Keeps files only as long as it runs, and needs 0.2 s to fetch one.
import { createInterface } from 'node:readline';

const files = new Map();
const methods = {
  hello: () => ({ name: 'slow', version: '1.0.0', protocol: 1, kinds: ['files'], actions: [{ name: 'keep', description: 'Keeps a file' }, { name: 'fetch', kind: 'read', description: 'What is in a file' }, { name: 'drop', description: 'Removes files' }] }),
  open: () => 1,
  close: () => null,
  call: ({ action, params }) => {
    const { name, bytes, prefix } = params ?? {};
    if (action === 'keep') files.set(name, bytes);
    if (action === 'drop') for (const name of files.keys()) if (name.startsWith(prefix)) files.delete(name);
    if (action === 'fetch') return new Promise(done => setTimeout(() => done(files.get(name) ?? null), 200));
    return ['keep', 'drop'].includes(action) ? null : Promise.reject(new Error(`unsupported action ${action}`));
  },
};
createInterface({ input: process.stdin }).on('line', async line => {
  const { id, method, ...request } = JSON.parse(line);
  if (method === 'shutdown') process.exit();
  const answer = Promise.resolve(methods[method]?.(request) ?? null);
  const said = await answer.then(result => ({ result }), ({ message }) => ({ error: { code: 'unsupported', message } }));
  console.log(JSON.stringify({ id, ...said }));
});
