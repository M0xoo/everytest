#!/usr/bin/env node
// A browser for tests of pages: the one that comes with EveryTest, with a place to change what goes past.
// EveryTest sends one JSON object per line to stdin and gets one back for each on stdout. What is written to stderr is shown.
import { spawn } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';

// EveryTest says where it is, and its browser is next to it.
const suffix = process.platform === 'win32' ? '.exe' : '';
const ours = spawn(join(dirname(realpathSync(process.env.EVERYTEST_EXECUTABLE)), `everytest-chromium${suffix}`), { stdio: ['pipe', 'pipe', 'inherit'] });
const tell = message => ours.stdin.write(JSON.stringify(message) + '\n');
const send = message => process.stdout.write(JSON.stringify(message) + '\n');

/** What was asked and is not answered yet, by its `id`. */
const asked = new Map();

const actions = {
  /** Return something to answer it here, or nothing to leave it to our browser. */
  async goto({ url }) {
    if (url.startsWith('https://production.example.com/')) throw failure('invalid', 'tests stay away from production');
  },
};

/** What goes back to EveryTest. Change `answer.result` here; an answer with an `error` has none. */
function answered(request, answer) {
  return answer;
}

const failure = (code, message) => Object.assign(new Error(message), { code });

async function ask(request) {
  try {
    const result = request.method === 'call' && Object.hasOwn(actions, request.action) ? await actions[request.action](request.params ?? {}) : undefined;
    if (result !== undefined) return send({ id: request.id, result });
  } catch (error) {
    return send({ id: request.id, error: { code: error.code ?? 'internal', message: error.message } });
  }
  asked.set(request.id, request);
  tell(request);
}

createInterface({ input: process.stdin }).on('line', line => ask(JSON.parse(line))).on('close', () => ours.stdin.end());
createInterface({ input: ours.stdout }).on('line', line => {
  const message = JSON.parse(line);
  // An event, such as a new address of the page, has no `id`.
  const request = asked.get(message.id);
  asked.delete(message.id);
  send(request ? answered(request, message) : message);
});
ours.on('error', error => { console.error(`our browser does not start: ${error.message}`); process.exit(1); });
ours.on('exit', code => process.exit(code ?? 1));
