// A report for EveryTest: hears what happens in a run, and writes it down.
// EveryTest writes a request per line to stdin, and reads an answer to each from stdout, all in JSON.
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { createInterface } from 'node:readline';

// This is the part to change. As it is, the report is a list in Markdown. What it answers is shown under the results.
// `options` is what the config has for this report, such as { file: 'results.md' }.
function written({ options, directory, tests, results }, { passed }) {
  const file = resolve(directory, options.file ?? 'results.md');
  const lines = tests.map(({ id, file, line, titles }) => {
    const last = results.get(id)?.at(-1);
    const why = last?.errors[0] ? `: ${last.errors[0].message.split('\n')[0]}` : '';
    return `- ${last?.status ?? 'did not run'}: ${titles.join(' › ')} (${file}:${line})${why}`;
  });
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `# ${passed ? 'Passed' : 'Failed'}\n\n${lines.join('\n')}\n`);
  return [`report: ${file}`];
}

// Each event that a report wants is an action. EveryTest does not send the others.
const events = {
  found: (run, { tests }) => void run.tests.push(...tests),
  // Comes once for each try of a test.
  ended: (run, result) => void run.results.set(result.test, [...(run.results.get(result.test) ?? []), result]),
  finished: (run, end) => ({ lines: written(run, end) }),
};

const runs = new Map();

const methods = {
  hello: () => ({
    name: 'NAME',
    version: '1.0.0',
    protocol: 1,
    kinds: ['report'],
    options: [{ name: 'file', description: 'Where to write it, from the folder of the config' }],
    actions: Object.keys(events).map(name => ({ name, description: `Hears of ${name}` })),
  }),

  // A session is one run. The number of the request will do as its name.
  open({ id, params }) {
    runs.set(id, { options: params.options, directory: params.directory, tests: [], results: new Map() });
    return id;
  },

  call({ session, action, params }) {
    if (!Object.hasOwn(events, action)) throw failure('unsupported', `unsupported action ${action}`);
    return events[action](runs.get(session), params);
  },

  close: ({ session }) => void runs.delete(session),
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
