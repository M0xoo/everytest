// The packed `everytest`: its types, its launcher, and what it says when a program is missing. Needs `node npm/build.mjs`.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { root, version } from '../../scripts/release/workspace.mjs';

const project = mkdtempSync(join(tmpdir(), 'everytest-npm-'));
after(() => rmSync(project, { recursive: true }));
const installed = join(project, 'node_modules/everytest');
mkdirSync(installed, { recursive: true });
spawnSync('tar', ['-xzf', join(root, `target/dist/npm/everytest-${version()}.tgz`), '--strip-components=1', '-C', installed]);

const run = (...command) => spawnSync(command[0], command.slice(1), { cwd: project, encoding: 'utf8' });

test('its types fit what plugins and Playwright do', () => {
  cpSync(join(root, 'npm/test/types.ts'), join(project, 'types.ts'));
  const compiler = process.env.TSC ?? join(root, 'npm/node_modules/typescript/bin/tsc');
  const options = ['--noEmit', '--strict', '--module', 'esnext', '--moduleResolution', 'bundler', '--target', 'es2022', '--skipLibCheck'];
  const { stdout, status } = run('node', compiler, ...options, 'types.ts');
  assert.equal(stdout, '');
  assert.equal(status, 0);
});

test('every action of a plugin has a type', () => {
  const types = readFileSync(join(installed, 'plugins.d.ts'), 'utf8');
  const folder = join(root, 'site/plugins');
  for (const file of readdirSync(folder).filter((name) => name.endsWith('.actions.json'))) {
    for (const { name } of JSON.parse(readFileSync(join(folder, file), 'utf8'))) {
      assert.match(types, new RegExp(`^  ${name}\\(`, 'm'), `${name} of ${file} is not in plugins.d.ts`);
    }
  }
});

test('without its program it says what to do', () => {
  const { stderr, status } = run(join(installed, 'bin/everytest'), 'check');
  assert.match(stderr, /everytest: (its program for .* is not installed|there is no program for)/);
  assert.equal(status, 1);
});

const [os, cpu] = [process.platform, process.arch];
for (const [layout, of] of [['beside it', 'node_modules'], ['inside it', 'node_modules/everytest/node_modules']]) {
  test(`it starts the program ${layout}, with every argument and exit code`, () => {
    const folder = join(project, of, `everytest-${os}-${cpu}`);
    mkdirSync(join(folder, 'bin'), { recursive: true });
    writeFileSync(join(folder, 'bin/everytest'), '#!/bin/sh\nprintf "<%s>" "$@"\nexit 7\n');
    chmodSync(join(folder, 'bin/everytest'), 0o755);
    const given = ['check', 'a b', '$HOME', '*', ''];
    for (const start of [[join(installed, 'bin/everytest')], ['node', join(installed, 'bin/everytest')]]) {
      const { stdout, status } = run(...start, ...given);
      assert.equal(stdout, given.map((one) => `<${one}>`).join(''));
      assert.equal(status, 7);
    }
    rmSync(folder, { recursive: true });
  });
}
