// What a computer needs to start machines, and what they leave on it, seen from outside of EveryTest.
import { accessSync, constants, existsSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { expect, test as base } from '../project';

function whyNot() {
  if (process.platform !== 'linux' || process.arch !== 'x64') return 'these machines need Linux on an x86-64 processor';
  try {
    accessSync('/dev/kvm', constants.R_OK | constants.W_OK);
  } catch {
    return 'you may not use /dev/kvm on this computer';
  }
}

const reason = whyNot();
if (reason && process.env.CI && process.platform === 'linux') throw new Error(reason);

export class Machines {
  constructor(readonly cache: string) {}

  /** Programs and folders of machines that are still there. */
  left() {
    const runs = join(this.cache, 'everytest/machines/runs');
    return [...running('firecracker'), ...running('everytest-vm'), ...(existsSync(runs) ? readdirSync(runs) : [])];
  }
}

export function running(name: string) {
  try {
    return execFileSync('pgrep', ['-a', name], { encoding: 'utf8' }).trim().split('\n');
  } catch {
    return [];
  }
}

export const test = base.extend<{ nothingStays: void }, { machines: Machines }>({
  // One for all tests, as the first start takes long.
  machines: [
    async ({}, use) => {
      const cache = mkdtempSync('/tmp/everytest-machines-');
      await use(new Machines(cache));
      rmSync(cache, { recursive: true, force: true });
    },
    { scope: 'worker' },
  ],
  nothingStays: [
    async ({ machines }, use) => {
      base.skip(!!reason, reason ?? '');
      await use();
      const since = Date.now();
      let told = false;
      while (machines.left().length && Date.now() - since < 60_000) {
        await new Promise((resolve) => setTimeout(resolve, 100));
        if (told || Date.now() - since < 8000) continue;
        told = true;
        const look = `date +%T.%N; ps -eo pid,ppid,pgid,stat,etimes,wchan:32,args --forest | grep -vE ' \\[|sha256sum|urandom' | cut -c1-220; find ${machines.cache}/everytest/machines/runs ${machines.cache}/everytest/machines/kept -maxdepth 2 -printf '%p %s %TT\\n'; for p in $(pgrep -f everytest-sandbox); do echo "== $p"; ls -l /proc/$p/fd; for t in /proc/$p/task/*; do echo "$(cat $t/comm) $(cat $t/wchan)"; sudo cat $t/stack; done; done`;
        console.log('LEFT', machines.left().join(' | '), '\n' + execFileSync('bash', ['-c', look + '; true'], { encoding: 'utf8' }));
      }
      console.log(`GONE after ${Date.now() - since} left ${machines.left().join(' ')}`);
    },
    { auto: true },
  ],
});
export { expect };
