// Stands between a test tool and its browser, for every tool in the same way: passes on what both say, writes down when,
// and has the browser record what it does. All times are of the clock that the browser's own records use.
// usage: node relay.mjs install [folder of Playwright's browsers]   puts it in the place of the browsers there
// It writes into the folder TIME_FOLDER, and is done with a browser once there is a file `.done` for it. TIME_ALL keeps
// everything the browser records, for looking at one test closely.
import { execFileSync, spawn } from 'node:child_process';
import { chmodSync, createWriteStream, existsSync, readdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { createServer, Socket } from 'node:net';
import { homedir } from 'node:os';
import { basename, join } from 'node:path';
import { NAMES } from './split.mjs';

const PROGRAMS = ['chrome-headless-shell', 'headless_shell', 'chrome'];
const isWindows = process.platform === 'win32';
const CATEGORIES = ['devtools.timeline', 'disabled-by-default-devtools.timeline', 'loading', 'blink.user_timing'];
/** Tools count from one. */
const OWN = 2_000_000_000;
const now = () => Number(process.hrtime.bigint() / 1000n);

function install(browsers) {
  if (isWindows) return installOnWindows(browsers);
  const script = readFileSync(join(import.meta.dirname, 'relay.sh'), 'utf8')
    .replace('NODE', process.execPath)
    .replace('RELAY', import.meta.filename);
  for (const browser of readdirSync(browsers).filter((name) => name.startsWith('chromium'))) {
    for (const folder of readdirSync(join(browsers, browser), { withFileTypes: true }).filter((entry) => entry.isDirectory())) {
      for (const name of PROGRAMS) {
        const program = join(browsers, browser, folder.name, name);
        if (!existsSync(program)) continue;
        if (!existsSync(`${program}.real`)) renameSync(program, `${program}.real`);
        writeFileSync(program, script);
        chmodSync(program, 0o755);
        console.log(program);
      }
    }
  }
}

/** Windows starts no scripts in the place of programs. */
function installOnWindows(browsers) {
  for (const browser of readdirSync(browsers).filter((name) => name.startsWith('chromium'))) {
    for (const file of readdirSync(join(browsers, browser), { recursive: true })) {
      if (!PROGRAMS.some((name) => basename(file) === `${name}.exe`)) continue;
      const program = join(browsers, browser, file);
      const real = program.replace(/\.exe$/, '.real.exe');
      if (!existsSync(real)) renameSync(program, real);
      execFileSync('rustc', ['--edition', '2024', '-O', '-o', program, join(import.meta.dirname, 'relay.rs')], { stdio: 'inherit' });
      console.log(program);
    }
  }
}

/** Calls `take` with every message of a stream, without the zero that ends it. */
function messages(stream, take, end) {
  let parts = [];
  stream.on('data', (data) => {
    let from = 0;
    for (let at = data.indexOf(0); at >= 0; at = data.indexOf(0, from)) {
      parts.push(data.subarray(from, at));
      take(parts.length === 1 ? parts[0] : Buffer.concat(parts));
      parts = [];
      from = at + 1;
    }
    if (from < data.length) parts.push(data.subarray(from));
  });
  stream.on('close', end);
  stream.on('error', end);
}

let count = 0;

/** The wall clock and ours at the same moment. Over minutes the two drift apart, and what Node adds up from its start with them. */
function clocks() {
  const before = Date.now();
  let wall;
  do wall = Date.now();
  while (wall === before);
  return { wall, at: now() };
}

function relay(folder, program, args, fromTool, toTool, ended) {
  const name = join(folder, `${Date.now()}-${process.pid}-${count++}`);
  const said = createWriteStream(`${name}.said`);
  const trace = createWriteStream(`${name}.trace`);
  const write = (stream, value) => stream.write(`${JSON.stringify(value)}\n`);
  write(said, clocks());

  const browser = spawn(program, args, { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] });
  const [, , , toBrowser, fromBrowser] = browser.stdio;
  for (const stream of [toBrowser, toTool]) stream.on('error', () => {});
  const zero = Buffer.from([0]);
  const pass = (stream, message) => {
    stream.cork();
    stream.write(message);
    stream.write(zero);
    stream.uncork();
  };
  const ask = (id, method, params) => pass(toBrowser, Buffer.from(JSON.stringify({ id: OWN + id, method, params })));

  const recorded = { recordMode: 'recordAsMuchAsPossible', includedCategories: CATEGORIES, excludedCategories: ['*'] };
  ask(1, 'Tracing.start', { transferMode: 'ReportEvents', traceConfig: recorded });

  let farewell;
  let isEnding = false;
  const finish = () => {
    if (isEnding) return;
    isEnding = true;
    ask(2, 'Tracing.end');
    setTimeout(over, 20_000).unref();
  };
  const over = () => {
    if (farewell) pass(toBrowser, farewell);
    else browser.kill('SIGKILL');
  };

  messages(
    fromTool,
    (message) => {
      const at = now();
      const isLast = message.subarray(0, 200).includes('"Browser.close"');
      if (isLast) farewell = Buffer.from(message);
      else pass(toBrowser, message);
      const { id, method, sessionId, params = {} } = JSON.parse(message);
      const { frameId, url, type, awaitPromise } = params;
      write(said, { at, to: 'browser', id, method, sessionId, frameId, url, type, awaitPromise, script: params.functionDeclaration?.slice(0, 300) });
      if (isLast) finish();
    },
    finish,
  );
  messages(fromBrowser, (message) => {
    const start = message.subarray(0, 40).toString('latin1');
    if (start.startsWith('{"method":"Tracing.')) {
      const { method, params } = JSON.parse(message);
      if (method === 'Tracing.tracingComplete') over();
      for (const event of params.value ?? []) if (process.env.TIME_ALL || NAMES.has(event.name)) write(trace, event);
      return;
    }
    if (Number(start.match(/^\{"id":(\d+)/)?.[1]) >= OWN) return;
    const at = now();
    pass(toTool, message);
    const { id, method, sessionId, params = {}, error } = JSON.parse(message);
    const { frameId, parentFrameId: parent, name: phase, targetInfo, sessionId: joined } = params;
    write(said, { at, to: 'tool', id, method, sessionId, frameId, parent, phase, joined, target: targetInfo?.targetId, error: error?.message });
  }, () => {});
  browser.on('exit', (code) => {
    said.end(() => trace.end(() => {
      writeFileSync(`${name}.done`, '');
      ended(code ?? 1);
    }));
  });
}

/** Records for relay.rs, which first says the folder, the program and its arguments. */
function serve() {
  createServer({ noDelay: true }, (tool) => {
    tool.on('error', () => {});
    let said = Buffer.alloc(0);
    const begin = () => {
      for (let part; (part = tool.read()); ) said = Buffer.concat([said, part]);
      const end = said.indexOf(0);
      if (end < 0) return;
      tool.off('readable', begin);
      if (end + 1 < said.length) tool.unshift(said.subarray(end + 1));
      const [folder, program, ...args] = said.subarray(0, end).toString().split('\n');
      relay(folder, program, args, tool, tool, () => tool.destroy());
    };
    tool.on('readable', begin);
  }).listen(4412, '127.0.0.1');
}

const [first, ...rest] = process.argv.slice(2);
if (first === 'install') install(rest[0] ?? process.env.PLAYWRIGHT_BROWSERS_PATH ?? (isWindows ? join(process.env.LOCALAPPDATA, 'ms-playwright') : join(homedir(), '.cache/ms-playwright')));
else if (first === 'serve') serve();
else relay(process.env.TIME_FOLDER, first, rest, new Socket({ fd: 3, writable: false }), new Socket({ fd: 4, readable: false }), process.exit);
