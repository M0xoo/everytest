import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

/** Tells EveryTest that the reporters were asked, as one that never was looks the same. */
export const finish = () => writeFileSync(join(process.env.EVERYTEST_REPORTS, 'finished'), '');

/** Says that it prints, so that `playwright merge-reports` does not tell what it reads. */
export default class Silence {
  printsToStdio() {
    return true;
  }

  onEnd() {
    finish();
  }
}
