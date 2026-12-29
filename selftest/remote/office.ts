// A project, and a machine to run its tests on. Whoever runs these tests has to be another EveryTest than the one that is
// tested, which is in EVERYTEST_UNDER_TEST.
//
// The machine is this computer, over an SSH server of its own. SELFTEST_SSH_CONFIG names another one: a config for ssh that
// has the host `box`, with an account that is only for this.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { test as base, expect } from 'everytest';

export { expect };

type Said = { stdout: string; stderr: string; exitCode: number };

export interface Office {
  /** A folder that goes when the test ends; `project` and `home` are in it. */
  folder: string;
  project: string;
  /** What a command sees of the environment. */
  env: Record<string, string>;
  everytest: string;
  write(files: Record<string, string>): void;
  read(path: string): string;
  has(path: string): boolean;
  /** Runs EveryTest in the project. */
  run(given: string[], env?: Record<string, string>): Promise<Said>;
  /** The same in another folder. */
  runIn(folder: string, given: string[], env?: Record<string, string>): Promise<Said>;
  /** Runs a command on the other machine, in the folder where the project is there. */
  there(command: string): Promise<string>;
  /** Runs a command here. */
  here(command: string): Promise<string>;
  /** Kills the connections of this test, as when a cable is pulled. */
  cut(signal?: string): Promise<void>;
}

const folder = __dirname;

export const test = base.extend<{ office: Office; host: string }, { machine: { config: string } }>({
  machine: [
    async ({}, use) => {
      await use({ config: process.env.SELFTEST_SSH_CONFIG ?? '' });
    },
    { scope: 'worker' },
  ],
  host: ['box', { option: true }],
  office: async ({ terminal, machine, host }, use) => {
    const everytest = process.env.EVERYTEST_UNDER_TEST;
    if (!everytest) throw new Error('EVERYTEST_UNDER_TEST has to be the path of the everytest to test');
    const all = realpathSync(mkdtempSync('/tmp/et-'));
    const [project, home, bin] = ['shop', 'home', 'bin'].map(name => join(all, name));
    for (const path of [project, home, bin]) mkdirSync(path);
    const own = join(all, 'machine');
    const sh = async (command: string, options = {}) => {
      const { stdout, stderr, exitCode } = await terminal.exec(['/bin/sh', '-c', command], options);
      if (exitCode !== 0) throw new Error(`${command}\nended with ${exitCode}\n${stdout}${stderr}`);
      return stdout;
    };
    if (!machine.config) await sh(`"${folder}/machine.sh" start "${own}"`);
    // Every test has an ssh of its own, which leaves the user's config alone and can be found among the processes.
    const config = join(all, 'ssh_config');
    writeFileSync(config, readFileSync(machine.config || join(own, 'ssh_config'), 'utf8'));
    writeFileSync(join(bin, 'ssh'), `#!/bin/sh\nexec /usr/bin/ssh -F "${config}" "$@"\n`, { mode: 0o755 });
    const env: Record<string, string> = {
      PATH: `${bin}:${process.env.PATH}`,
      HOME: home,
      XDG_CACHE_HOME: join(home, '.cache'),
      XDG_CONFIG_HOME: join(home, '.config'),
      GIT_CONFIG_GLOBAL: '/dev/null',
      NO_COLOR: '1',
    };
    // It counts by being there, even if it is empty.
    const without = ['env', '-u', 'CI'];
    const office: Office = {
      folder: all,
      project,
      env,
      everytest,
      write(files) {
        for (const [path, content] of Object.entries(files)) {
          mkdirSync(dirname(join(project, path)), { recursive: true });
          writeFileSync(join(project, path), content);
        }
      },
      read: path => readFileSync(join(project, path), 'utf8'),
      has: path => existsSync(join(project, path)),
      run: (given, more) => office.runIn(project, given, more),
      runIn: (folder, given, more = {}) =>
        terminal.exec([...without, ...pairs({ ...env, ...more }), everytest, ...given], { cwd: folder }),
      there: command => sh(`"${bin}/ssh" ${host} 'cd ~/everytest/*/shop && ${command}'`),
      here: command => sh(command, { cwd: project }),
      async cut(signal = 'KILL') {
        // In brackets, as this shell has the pattern in its own command and is not meant.
        await sh(`pkill -${signal} -f "[s]sh -F ${config} -T" || true`);
      },
    };
    office.write({
      'machines.yml': `office:\n  machines:\n    linux: { ssh: ${host} }\n`,
      '.gitignore': '.everytest/\ntest-results/\nnode_modules/\nlocal.json\n.env\n',
      'everytest.config.ts': `import { defineConfig } from 'everytest';\nexport default defineConfig({ testDir: 'tests' });\n`,
      'tests/sums.spec.ts': `import { test, expect } from 'everytest';\ntest('adds', () => {\n  expect(1 + 1).toBe(2);\n});\n`,
    });
    await sh('git init -q . && git add -A && git -c user.name=t -c user.email=t@t commit -qm first', { cwd: project });
    await use(office);
    await office.cut();
    // Its session, and what it kept, go before the folder does.
    if (machine.config) {
      await sh(`"${bin}/ssh" ${host} 'pkill -u $(id -u) -f "[e]verytest session" ; rm -rf ~/everytest' || true`);
    } else {
      await sh(`pkill -f "^${own}/my home/.*everytest session" ; "${folder}/machine.sh" stop "${own}" || true`);
    }
    rmSync(all, { recursive: true, force: true });
  },
});

/** For `env`: a variable for each. */
export function pairs(variables: Record<string, string>): string[] {
  return Object.entries(variables).map(([name, value]) => `${name}=${value}`);
}

/** A test that prints numbers for some seconds. */
export function counting(lines: number, pause: number): string {
  return `import { test } from 'everytest';
test('counts', async () => {
  for (let line = 1; line <= ${lines}; line++) {
    console.log('line ' + line);
    await new Promise(resolve => setTimeout(resolve, ${pause}));
  }
});
`;
}

/** The numbers such a test printed. */
export function counted(said: string): number[] {
  return [...said.matchAll(/^\s*line (\d+)\s*$/gm)].map(match => Number(match[1]));
}

export const upTo = (last: number): number[] => Array.from({ length: last }, (_, index) => index + 1);
