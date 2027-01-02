// Gives a run that is over to reporters that EveryTest does not have itself, with the `playwright merge-reports` of the
// project. This file is the program, the config that Playwright reads, and nothing the tests see.
// usage: EVERYTEST_REPORTS=<folder with the blob report and reporters.json> node reports.mjs
import { readFileSync, realpathSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { finish } from './silence.mjs';

const BUILT_IN = ['html', 'failures', 'perfetto', 'coverage'];
const own = fileURLToPath(import.meta.url);
const folder = process.env.EVERYTEST_REPORTS;
const { root, testDir, reporters } = JSON.parse(readFileSync(join(folder, 'reporters.json'), 'utf8'));
const { resolve } = createRequire(join(root, 'package.json'));

const known = reporters.map(([name, options]) => [
  BUILT_IN.includes(name) ? name : resolve(name),
  { configDir: root, ...options },
]);

export default { testDir, reporter: [...known, [join(dirname(own), 'silence.mjs')]] };

// `own` has no links in it, and what was started may have.
if (realpathSync(process.argv[1]) === own) {
  const installed = ['@playwright/test', 'playwright'].map((name) => {
    try {
      return dirname(resolve(`${name}/package.json`));
    } catch {
      return null;
    }
  });
  const home = installed.find(Boolean);
  if (!home) {
    console.error(`  ! no ${reporters.map(([name]) => name).join(', ')} report, as @playwright/test is not installed here`);
    finish();
    process.exit(0);
  }
  const cli = join(home, 'cli.js');
  process.argv = [process.argv[0], cli, 'merge-reports', '--config', own, folder];
  await import(pathToFileURL(cli).href);
}
