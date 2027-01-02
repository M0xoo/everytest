import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const REPAIRED = 'changes a todo';
const HURL = { version: '8.1.0', sha256: 'b497e7ab328100c507f1f3323ebe7cc5990d831ae4f9473b74d40b02971da4ca' };

export default {
  platform: 'api',
  name: 'Todos over HTTP',
  tests: [
    'creates a todo', 'changes a todo', 'deletes a todo', 'lists only what is done',
    'says that a title is missing', 'lets nobody in without a token', 'does not find what is not there', 'answers in JSON',
  ],
  copies: 25,
  repaired: REPAIRED,
  servers: ['server.mjs'],
  /** It has about as much to do as the tools, so it matters where it runs. */
  isServerBusy: true,
  /** The gate lets EveryTest take at most this part of its time. */
  rival: { name: 'Hurl', most: 0.9 },
  /** Every request that the server got, and its answer. */
  effect: (lines) => lines('log'),
  async ready() {
    for (let i = 0; i < 100; i++) {
      if (await fetch('http://127.0.0.1:4311/health').then(({ ok }) => ok, () => false)) return;
      await new Promise((done) => setTimeout(done, 50));
    }
    throw new Error('the server does not answer');
  },
  /** Without this every run would get a longer list than the one before it. */
  reset: () => fetch('http://127.0.0.1:4311/forget'),
  prepare({ tools, must, work }) {
    if (!tools.some(({ name }) => name === 'Hurl')) return {};
    const name = `hurl-${HURL.version}-x86_64-unknown-linux-gnu`;
    const release = `https://github.com/Orange-OpenSource/hurl/releases/download/${HURL.version}/${name}.tar.gz`;
    must('curl', ['-fsSL', '-o', 'hurl.tar.gz', release], work);
    const found = createHash('sha256').update(readFileSync(join(work, 'hurl.tar.gz'))).digest('hex');
    if (found !== HURL.sha256) throw new Error(`hurl.tar.gz has the checksum ${found}, not ${HURL.sha256}`);
    must('tar', ['-xzf', 'hurl.tar.gz'], work);
    const hurl = join(work, name, 'bin/hurl');
    execFileSync(hurl, ['--version'], { stdio: 'inherit' });
    return { HURL: hurl };
  },
  tools: [
    {
      name: 'EveryTest',
      folder: 'playwright',
      repeat: { files: /\.spec\.ts$/ },
      edit: { file: 'todos.spec.ts', right: 'done: true }); // changed', wrong: 'done: false }); // changed' },
      run: ({ everytest, report, atOnce, warm, only }) => ({
        command: [everytest, 'check', ...(warm ? [] : ['--no-session']), '-j', String(atOnce), '--reporter', 'list,junit', ...(only ? ['-g', REPAIRED] : [])],
        env: { PLAYWRIGHT_JUNIT_OUTPUT_FILE: join(report, 'report.xml') },
      }),
    },
    {
      name: 'Playwright',
      version: '1.66.1',
      how: 'its request, without a browser',
      folder: 'playwright',
      repeat: { files: /\.spec\.ts$/ },
      edit: { file: 'todos.spec.ts', right: 'done: true }); // changed', wrong: 'done: false }); // changed' },
      run: ({ at, report, atOnce, only }) => ({
        command: [join(at, 'node_modules/.bin/playwright'), 'test', '-j', String(atOnce), '--reporter', 'list,junit', ...(only ? ['-g', REPAIRED] : [])],
        env: { PLAYWRIGHT_JUNIT_OUTPUT_FILE: join(report, 'report.xml') },
      }),
    },
    {
      name: 'Hurl',
      version: HURL.version,
      how: 'one file per test',
      folder: 'hurl',
      repeat: { files: /\.hurl$/ },
      edit: { file: 'changes-a-todo.hurl', right: 'jsonpath "$.done" == true', wrong: 'jsonpath "$.done" == false' },
      run: ({ report, atOnce, only }) => ({
        command: ['sh', '-c', `exec "$HURL" --test --jobs ${atOnce} --report-junit '${join(report, 'report.xml')}' ${only ? 'changes-a-todo.hurl' : '*.hurl'}`],
      }),
    },
    {
      name: 'Newman',
      version: '6.2.3',
      how: 'one request after another, as it always runs',
      folder: 'newman',
      isSerial: true,
      repeat: {
        files: /^todos\.json$/,
        items(text, copies) {
          const collection = JSON.parse(text);
          return JSON.stringify({ ...collection, item: Array.from({ length: copies }, () => collection.item).flat() }, null, 2);
        },
      },
      edit: { file: 'todos.json', right: 'pm.expect(pm.response.json().done).to.equal(true)', wrong: 'pm.expect(pm.response.json().done).to.equal(false)' },
      run: ({ at, report, only }) => ({
        command: [join(at, 'node_modules/.bin/newman'), 'run', 'todos.json', '--reporters', 'cli,junit', '--reporter-junit-export', join(report, 'report.xml'),
          ...(only ? ['--folder', REPAIRED] : [])],
      }),
    },
  ],
};
