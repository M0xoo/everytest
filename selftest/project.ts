// A project of its own for every test, in which the EveryTest under test runs.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test as base } from 'everytest';

export { expect } from 'everytest';

export const everytest = process.env.EVERYTEST_UNDER_TEST!;
if (!everytest) throw new Error('EVERYTEST_UNDER_TEST has to be the path of the everytest to test');
if (realpathSync(everytest) === realpathSync(process.execPath)) throw new Error('this everytest cannot judge itself');

/** On a Mac the usual folder is too deep for the name of a socket. */
const temporary = process.platform === 'win32' ? tmpdir() : '/tmp';

/** A word as our commands name it for a shell of this system. */
export const quoted = (word: string) => (process.platform === 'win32' ? `"${word}"` : `'${word.replaceAll("'", "'\\''")}'`);

/** Windows starts no scripts, so it gets a program that has `sh` run this one. */
function startWithShell(script: string) {
  const code = `using System.Diagnostics; class Start { static int Main(string[] given) {
    var words = "\\"${script.replaceAll('\\', '/')}\\"";
    foreach (var word in given) words += " \\"" + word + "\\"";
    var shell = Process.Start(new ProcessStartInfo("sh", words) { UseShellExecute = false });
    shell.WaitForExit(); return shell.ExitCode; } }`;
  const build = `Add-Type -OutputType ConsoleApplication -OutputAssembly '${script}.exe' -TypeDefinition '${code}'`;
  writeFileSync(`${script}.ps1`, build);
  execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', `${script}.ps1`]);
}

type Environment = Record<string, string | null>;

export class Project {
  directory = realpathSync.native(mkdtempSync(join(temporary, 'everytest-')));
  env: Environment = { NO_COLOR: '1', CI: null, FORCE_COLOR: null, EVERYTEST_RUNTIME: null, XDG_CACHE_HOME: this.at('cache') };

  constructor(private terminal) {}

  at(name: string) {
    return join(this.directory, name);
  }

  write(files: Record<string, string>) {
    for (const [name, text] of Object.entries(files)) {
      mkdirSync(dirname(this.at(name)), { recursive: true });
      writeFileSync(this.at(name), text);
    }
  }

  /** Writes a program that runs `script` in a shell. */
  program(name: string, script: string) {
    this.write({ [name]: `#!/bin/sh\n${script}\n` });
    chmodSync(this.at(name), 0o755);
    if (process.platform === 'win32' && !this.has(`${name}.exe`)) startWithShell(this.at(name));
  }

  copy(folder: string) {
    cpSync(folder, this.directory, { recursive: true });
  }

  read(name: string) {
    return readFileSync(this.at(name), 'utf8');
  }

  has(name: string) {
    return existsSync(this.at(name));
  }

  edit(name: string, from: string, to: string) {
    const text = this.read(name);
    if (!text.includes(from)) throw new Error(`${name} has no ${from}`);
    writeFileSync(this.at(name), text.replace(from, () => to));
  }

  /** What is kept of its runs: the name of each, and what happened. */
  runs(folder = '') {
    const all = join(folder, '.everytest/runs');
    const names = this.has(all) ? readdirSync(this.at(all)).filter((name) => name !== '.gitignore') : [];
    return names.sort().map((name) => {
      const lines = this.read(join(all, name, 'events.jsonl')).trimEnd().split('\n');
      return { name, events: lines.map((line) => JSON.parse(line)) };
    });
  }

  async run(command: string | string[], env: Environment = {}) {
    const { stdout, stderr, exitCode } = await this.terminal.exec(command, { cwd: this.directory, env: { ...this.env, ...env } });
    return { exitCode, stdout, stderr, said: stdout + stderr };
  }

  /** Runs tests from scratch, as in CI. */
  check(...given: string[]) {
    return this.run([everytest, 'check', '--no-session', ...given]);
  }

  /** Runs tests with a session, as somebody at a computer does. */
  checkAgain(...given: string[]) {
    return this.run([everytest, 'check', ...given]);
  }

  /** As when somebody at this computer said yes to these programs of the project. */
  agree(...programs: string[]) {
    const checksums = programs.map((name) => createHash('sha256').update(readFileSync(this.at(name))).digest('hex'));
    this.write({ 'settings/everytest/agreed.json': JSON.stringify({ checksums }) });
    this.env.XDG_CONFIG_HOME = this.at('settings');
    this.env.CI = null;
  }

  stop() {
    return this.run([everytest, 'stop']);
  }

  /** What `everytest check` wrote about the last run. */
  lastRun() {
    return JSON.parse(this.read('.everytest/last-run.json'));
  }
}

export const test = base.extend<{ project: Project }>({
  project: async ({ terminal }, use) => {
    const project = new Project(terminal);
    await use(project);
    await project.run([everytest, 'stop', '--all']);
    // Windows may take seconds to clear away a browser that was killed in there.
    rmSync(project.directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  },
});

/** What is in the files of an archive. Windows has no `unzip`, but its `tar` reads them. */
export function unzip(path: string, ...names: string[]) {
  const [program, option] = process.platform === 'win32' ? [`${process.env.SystemRoot}\\System32\\tar.exe`, '-xOf'] : ['unzip', '-p'];
  return execFileSync(program, [option, path, ...names]).toString();
}

const given = new Set<number>();

/**
 * A port that nothing listens on, and that no test beside this one gets. One from the system may go to a neighbour as well,
 * who then answers in the place of a server that is still starting. The system gives none below 32768.
 */
export async function freePort(): Promise<number> {
  const first = 12_000 + (Number(process.env.TEST_PARALLEL_INDEX ?? 0) % 20) * 1000;
  while (true) {
    const port = first + Math.floor(Math.random() * 1000);
    if (given.has(port)) continue;
    const server = createServer();
    const isFree = await new Promise<boolean>((resolve) => {
      server.once('error', () => resolve(false));
      server.listen(port, '127.0.0.1', () => resolve(true));
    });
    if (!isFree) continue;
    await new Promise((resolve) => server.close(resolve));
    given.add(port);
    return port;
  }
}
