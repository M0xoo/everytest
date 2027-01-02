import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test as base } from 'everytest';

const server = 'http://localhost:48613';
const installer = join(__dirname, '../../install.sh');
const dist = process.env.EVERYTEST_DIST ?? join(__dirname, '../../target/dist');

const FIRST_TEST = `import { test, expect } from 'everytest';

test('says hello', async ({ terminal }) => {
  await terminal.run('echo "Hello Ada"');
  await expect(terminal.getByText('Hello Ada')).toBeVisible();
  await expect(terminal).toHaveExitCode(0);
});
`;

/** A home folder and a project of a user who has nothing yet. */
export const test = base.extend({
  home: async ({ terminal }, use) => {
    const isPacked = existsSync(join(dist, 'npm'));
    const why = `there is no packed release in ${dist}: see scripts/release/README.md`;
    if (!isPacked && process.env.SELFTEST_NAMED) throw new Error(why);
    base.skip(!isPacked, why);
    const path = realpathSync(mkdtempSync(join(tmpdir(), 'everytest-home-')));
    const project = join(path, 'shop');
    mkdirSync(join(project, 'tests'), { recursive: true });
    writeFileSync(join(project, 'package.json'), '{ "name": "shop", "private": true }\n');
    writeFileSync(join(project, 'tests/hello.spec.ts'), FIRST_TEST);
    const run = (command: string, more = {}) =>
      terminal.exec(['/bin/sh', '-c', command], {
        cwd: project,
        env: {
          HOME: path,
          SHELL: '/bin/sh',
          PATH: process.env.PATH,
          EVERYTEST_DOWNLOADS: server,
          EVERYTEST_INSTALL: null,
          EVERYTEST_VERSION: null,
          EVERYTEST_CHROMIUM: null,
          PLAYWRIGHT_BROWSERS_PATH: null,
          XDG_CACHE_HOME: null,
          XDG_CONFIG_HOME: null,
          XDG_DATA_HOME: null,
          ZDOTDIR: null,
          npm_config_registry: server,
          npm_config_update_notifier: 'false',
          ...more,
        },
      });
    const install = (more = {}) => run(`cat '${installer}' | sh`, more);
    const program = join(path, '.everytest/bin/everytest');
    await use({ path, project, program, server, installer, run, install });
    for (const one of [program, join(project, 'node_modules/.bin/everytest')]) if (existsSync(one)) await run(`'${one}' stop`);
    rmSync(path, { recursive: true, force: true });
  },
});
