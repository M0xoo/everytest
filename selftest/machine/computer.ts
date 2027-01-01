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
      await expect.poll(() => machines.left(), { timeout: 10_000 }).toEqual([]);
    },
    { auto: true },
  ],
});
export { expect };
