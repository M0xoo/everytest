import { spawn } from 'node:child_process';
import { cpus } from 'node:os';
import pty from 'node-pty';

const ARGS = ['-NoProfile', '-NoLogo'];
const LIMIT = 60_000;

function piped() {
  return new Promise((done) => {
    const from = performance.now();
    const child = spawn('powershell', ARGS);
    let text = '';
    const end = (ms) => { clearTimeout(timer); child.kill(); done(ms); };
    const timer = setTimeout(() => end(LIMIT), LIMIT);
    child.stdout.on('data', (data) => { text += data; if (/PS .*>/.test(text)) end(performance.now() - from); });
    child.stdin.write('\r\n');
  });
}

function console_() {
  return new Promise((done) => {
    const from = performance.now();
    const child = pty.spawn('powershell.exe', ARGS, { cols: 100, rows: 20 });
    let text = '';
    let ms;
    const timer = setTimeout(() => { console.log(`no prompt in ${LIMIT} ms`); process.exit(1); }, LIMIT);
    child.onData((data) => { text += data; if (!ms && /PS .*>/.test(text)) { ms = performance.now() - from; child.write('exit\r'); } });
    child.onExit(() => { clearTimeout(timer); done(ms); });
  });
}

// busy: loops that only calculate. starts: programs started one after the other, as a run of many tests does.
function load(busy, starts) {
  const children = new Set();
  let on = true;
  for (let i = 0; i < busy; i++) children.add(spawn(process.execPath, ['-e', 'for(;;);']));
  const next = () => {
    if (!on) return;
    const child = spawn(process.execPath, ['-e', 'for(const t=Date.now();Date.now()-t<300;);']);
    children.add(child);
    child.on('exit', () => { children.delete(child); next(); });
  };
  for (let i = 0; i < starts; i++) next();
  return () => { on = false; for (const child of children) child.kill(); };
}

const row = (name, all) => {
  const sorted = [...all].sort((a, b) => a - b);
  const s = (ms) => (ms / 1000).toFixed(2);
  console.log(`${name}: median ${s(sorted[sorted.length >> 1])} s, slowest ${s(sorted.at(-1))} s, over 5 s ${all.filter((ms) => ms > 5000).length} of ${all.length} | in order ${all.slice(0, 5).map(s).join(' ')}`);
};

const cores = cpus().length;
console.log(`${cores} cores`);
const [how, start] = process.argv[2] === 'pipes' ? ['pipes', piped] : ['console', console_];
row(`first start, ${how}`, [await start()]);
for (const [name, busy, starts] of [['idle', 0, 0], ['busy x1', cores, 0], ['busy x3', cores * 3, 0], ['starts x1', 0, cores], ['starts x3', 0, cores * 3]]) {
  const stop = load(busy, starts);
  await new Promise((r) => setTimeout(r, 1000));
  const all = [];
  for (let i = 0; i < 12; i++) all.push(await start());
  row(`${name}, ${how}`, all);
  stop();
}
process.exit(0);
