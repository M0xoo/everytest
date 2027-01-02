// A plugin for EveryTest: makes tests of files in a format of its own, here lines such as `2 + 3 = 5` in files that end in .cases.
// EveryTest writes a request per line to stdin, and reads an answer to each from stdout, all in JSON.
import { createInterface } from 'node:readline';

const isOurs = file => file.endsWith('.cases');

// This is the part to change: a file as a test in TypeScript, line by line. Each line of the code says which line of the
// original it stands for. Failures, `file:line` on the command line and Studio go by that.
function written(source) {
  const code = [{ text: "import { expect, test } from 'everytest';", line: 1 }];
  const errors = [];
  let tests = 0;
  for (const [index, text] of source.split('\n').entries()) {
    const line = index + 1;
    if (!text.trim() || text.startsWith('#')) continue;
    const parts = /^\s*(-?[\d.]+)\s*([-+*\/])\s*(-?[\d.]+)\s*=\s*(-?[\d.]+)\s*$/.exec(text);
    if (!parts) {
      errors.push({ line, column: 1, message: `expected something like 2 + 3 = 5, and found ${text.trim()}` });
      continue;
    }
    const [, first, sign, second, result] = parts;
    code.push({ text: `test(${JSON.stringify(text.trim())}, () => {`, line });
    code.push({ text: `  expect((${first}) ${sign} (${second})).toBe(${result});`, line });
    code.push({ text: '});', line });
    tests += 1;
  }
  return { code: code.map(({ text }) => text).join('\n'), lines: code.map(({ line }) => line), tests, errors };
}

const actions = {
  claims: ({ files }) => ({ files: files.filter(isOurs) }),
  translate: ({ source }) => written(source),
};

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['format'],
    options: [],
    actions: [
      { name: 'claims', kind: 'read', description: 'Which files are its own' },
      { name: 'translate', kind: 'read', description: 'A file as a test' },
    ],
  }),
  open: ({ id }) => id,
  call({ action, params }) {
    if (!Object.hasOwn(actions, action)) throw Object.assign(new Error(`unsupported action ${action}`), { code: 'unsupported' });
    return actions[action](params);
  },
};

const send = message => process.stdout.write(JSON.stringify(message) + '\n');

for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, ...request } = JSON.parse(line);
  if (method === 'shutdown') break;
  try {
    send({ id, result: (await methods[method]?.({ id, ...request })) ?? null });
  } catch (error) {
    send({ id, error: { code: error.code === 'unsupported' ? 'unsupported' : 'internal', message: error.message } });
  }
}
