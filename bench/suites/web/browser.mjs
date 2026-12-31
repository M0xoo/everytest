// Which browser opened a page, as the system tells it and not the tool that started it. Linux and Windows only.
import { spawnSync } from 'node:child_process';
import { basename } from 'node:path';

const say = (command, ...args) => spawnSync(command, args, { encoding: 'utf8' }).stdout?.trim() ?? '';
const programOf = (pid) => say('sudo', '-n', 'readlink', `/proc/${pid}/exe`);
const versions = new Map();

/** Starting PowerShell takes a second, so each process is asked about once. */
function onWindows(from, port) {
  const connection = new RegExp(`:${from}\\s+\\S+:${port}\\s+\\S+\\s+(\\d+)`);
  const pid = connection.exec(say('netstat', '-ano', '-p', 'TCP'))?.[1];
  if (!pid) return null;
  if (!versions.has(pid)) {
    const [program, version] = say('powershell', '-NoProfile', '-Command', `$p = (Get-Process -Id ${pid}).Path; $p; (Get-Item $p).VersionInfo.ProductVersion`).split(/\r?\n/);
    // The headless shell has no version in its file, but says it.
    const said = version || /\d+(\.\d+){3}/.exec(program ? say(program, '--version') : '')?.[0];
    versions.set(pid, program ? `${basename(program, '.exe')} ${said ?? 'of unknown version'}` : null);
  }
  return versions.get(pid);
}

/** Program and version of the browser at the other end of a connection to `port`, or null. */
export function browserAt(from, port, agent = '') {
  if (process.platform === 'win32') return onWindows(from, port);
  if (process.platform !== 'linux') return null;
  const peer = /pid=(\d+)/.exec(say('sudo', '-n', 'ss', '-Htnp', `sport = :${from} and dport = :${port}`))?.[1];
  if (!peer) return null;
  // Cypress fetches pages for its browser, which it started itself.
  const all = say('ps', '-eo', 'pid=,ppid=').split('\n').map((line) => line.trim().split(/\s+/));
  const below = [peer];
  for (const parent of below) below.push(...all.filter(([, ppid]) => ppid === parent).map(([pid]) => pid));
  const programs = below.map(programOf);
  const program = programs.find((path) => basename(path).startsWith('chrom') && !path.includes('chromedriver')) ?? programs[0];
  if (!program) return null;
  if (!versions.has(program)) {
    const said = basename(program).startsWith('chrom') ? say(program, '--version') : agent;
    versions.set(program, `${basename(program)} ${/\d+(\.\d+){3}/.exec(said)?.[0] ?? 'of unknown version'}`);
  }
  return versions.get(program);
}
