// A project of its own for every test, in which the EveryTest under test runs.
import { execFileSync } from 'node:child_process';
import { appendFileSync, cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, rmdirSync, unlinkSync, writeFileSync } from 'node:fs';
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

  async run(command: string[], env: Environment = {}) {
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

  stop() {
    return this.run([everytest, 'stop']);
  }

  /** What `everytest check` wrote about the last run. */
  lastRun() {
    return JSON.parse(this.read('.everytest/last-run.json'));
  }
}

/** Every path that is still there and cannot be deleted, with the reason. */
function stuck(path: string): string[] {
  let isFolder = false;
  try {
    isFolder = lstatSync(path).isDirectory();
  } catch (error: any) {
    return [`${path}: cannot be looked at: ${error.message}`];
  }
  const found: string[] = [];
  if (isFolder) for (const name of readdirSync(path)) found.push(...stuck(join(path, name)));
  try {
    if (isFolder) rmdirSync(path);
    else unlinkSync(path);
  } catch (error: any) {
    found.push(`${path}: ${error.message}`);
  }
  return found;
}

/** What keeps a folder from being deleted, and for how long. */
function remove(directory: string) {
  const began = performance.now();
  try {
    rmSync(directory, { recursive: true, force: true });
    return;
  } catch (error: any) {
    const log = [`${(performance.now() - began).toFixed(1)} ms: ${test.info().titlePath.join(' > ')}: ${error.message}`];
    log.push('    ' + execFileSync(process.env.WHO!, [directory]).toString().trim().replaceAll('\n', '\n    '));
    let last = '';
    while (existsSync(directory) && performance.now() - began < 10_000) {
      const now = stuck(directory).join('\n    ');
      if (now !== last) log.push(`  ${(performance.now() - began).toFixed(1)} ms\n    ${now}`);
      last = now;
    }
    log.push(`  gone after ${(performance.now() - began).toFixed(1)} ms`);
    appendFileSync(process.env.HELD!, log.join('\n') + '\n');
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

/**
 * A port that nothing listens on, and that no test beside this one gets. One from the system may go to a neighbour as well,
 * who then answers in the place of a server that is still starting. The system gives none below 32768.
 */
export async function freePort(): Promise<number> {
  const first = 12_000 + (Number(process.env.TEST_PARALLEL_INDEX ?? 0) % 20) * 1000;
  while (true) {
    const port = first + Math.floor(Math.random() * 1000);
    const server = createServer();
    const isFree = await new Promise<boolean>((resolve) => {
      server.once('error', () => resolve(false));
      server.listen(port, '127.0.0.1', () => resolve(true));
    });
    if (!isFree) continue;
    await new Promise((resolve) => server.close(resolve));
    return port;
  }
}
