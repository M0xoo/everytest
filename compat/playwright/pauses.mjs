// When Playwright looks again. A suite written for it may pass only because of these pauses.
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

/** Of `expect.poll` and `toPass`, in milliseconds. The last one is taken again and again. */
export const POLL = [100, 250, 500, 1000];

let minor;

/** Between two looks of an `expect` at a page, for the Playwright installed at `root`. */
export function pausesOfPage(root, timeout) {
  minor ??= installed(root);
  if (minor < 60) return [0, 100, 250, 500, 1000];
  // A long pause would leave too little of a short time.
  return [0, 20, 50, 100, 100, 500].filter((pause) => !timeout || pause <= timeout / 5);
}

/** The 58 of 1.58.1. */
function installed(root) {
  for (let folder = root; ; folder = dirname(folder)) {
    try {
      const { version } = JSON.parse(readFileSync(join(folder, 'node_modules/@playwright/test/package.json'), 'utf8'));
      return Number(version.split('.')[1]);
    } catch {
      if (folder === dirname(folder)) return Infinity;
    }
  }
}
