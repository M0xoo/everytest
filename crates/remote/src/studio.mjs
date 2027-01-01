// A plugin for EveryTest: a page in Studio, and lines to a run or a failure, here with the tickets of a JSON file.
// It only says what there is, and Studio draws it.
// EveryTest writes a request per line to stdin, and reads an answer to each from stdout, all in JSON.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createInterface } from 'node:readline';

const read = file => (existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : []);
const named = test => [test.file, ...test.titles].join(' › ');

// These are the parts to change. First the pages in the side bar, and what each shows.
const pages = {
  tickets: {
    name: 'Tickets',
    show({ file }) {
      const tickets = read(file);
      if (!tickets.length) return { blocks: [{ block: 'sentence', text: 'No failure has a ticket.', tone: 'quiet' }] };
      return { blocks: [{ block: 'list', rows: tickets.map(({ id, test, error }) => ({ text: test, more: error, end: id })) }] };
    },
  },
};

// What to say next to a run, or to a test in it.
function about({ file }, { test }) {
  if (test?.status !== 'failed') return { blocks: [] };
  const ticket = read(file).find(ticket => ticket.test === named(test));
  if (ticket) return { blocks: [{ block: 'sentence', text: `${ticket.id} is about this.` }] };
  return { blocks: [{ block: 'action', id: 'make', name: 'Make a ticket' }] };
}

// What the buttons do.
const buttons = {
  make({ file }, { about }) {
    const tickets = read(file);
    const id = `T-${tickets.length + 1}`;
    writeFileSync(file, JSON.stringify([...tickets, { id, test: named(about.test), error: about.test.error }], null, 2));
    return { said: `${id} is made` };
  },
};

const actions = {
  pages: () => ({ pages: Object.entries(pages).map(([id, { name }]) => ({ id, name })) }),

  page(project, { page }) {
    if (!Object.hasOwn(pages, page)) throw failure('invalid', `there is no page ${page}`);
    return pages[page].show(project);
  },

  about,

  act(project, { action, press, ...where }) {
    if (!Object.hasOwn(buttons, action)) throw failure('invalid', `there is no button ${action}`);
    // The same press comes again if its answer got lost, and must not make a second ticket.
    if (!project.done.has(press)) project.done.set(press, buttons[action](project, where));
    return project.done.get(press);
  },
};

const projects = new Map();

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['studio'],
    options: [
      { name: 'file', description: 'The JSON file with the tickets' },
    ],
    actions: [
      { name: 'pages', kind: 'read', description: 'Which pages there are' },
      { name: 'page', kind: 'read', description: 'What a page shows' },
      { name: 'about', kind: 'read', description: 'What to say next to a run or a test' },
      { name: 'act', kind: 'act', description: 'What a button does' },
    ],
  }),

  open({ id, params: { options, directory } }) {
    if (!options.file) throw failure('invalid', 'the option `file` is missing');
    if (!directory) throw failure('invalid', 'the tickets are in the folder of the project, which is not on this computer');
    projects.set(id, { file: resolve(directory, options.file), done: new Map() });
    return id;
  },

  call({ session, action, params }) {
    if (!Object.hasOwn(actions, action)) throw failure('unsupported', `unsupported action ${action}`);
    return actions[action](projects.get(session), params);
  },

  close: ({ session }) => void projects.delete(session),
};

const failure = (code, message) => Object.assign(new Error(message), { code });
const send = message => process.stdout.write(JSON.stringify(message) + '\n');

for await (const line of createInterface({ input: process.stdin })) {
  const { id, method, ...request } = JSON.parse(line);
  if (method === 'shutdown') break;
  try {
    send({ id, result: (await methods[method]?.({ id, ...request })) ?? null });
  } catch (error) {
    send({ id, error: { code: ['invalid', 'unsupported'].includes(error.code) ? error.code : 'internal', message: error.message } });
  }
}
