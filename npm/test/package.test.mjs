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
  const folders = ['crates/app-sdk/src', ...['android', 'database', 'desktop', 'ios', 'terminal'].map((name) => `plugins/${name}/src`)];
  for (const folder of folders) {
    const files = readdirSync(join(root, folder)).map((file) => readFileSync(join(root, folder, file), 'utf8'));
    const names = [...files.join('\n').matchAll(/\(\s*ActionKind::\w+,\s*"(\w+)"/g)].map(([, name]) => name);
    assert.ok(names.length > 0, folder);
    for (const name of names) {
      assert.match(types, new RegExp(`^  ${name}\\(`, 'm'), `${name} of ${folder} is not in plugins.d.ts`);
    }
  }
});

test('without its program it says what to do', () => {
  const { stderr, status } = run(join(installed, 'bin/everytest'), 'check');
  assert.match(stderr, /everytest: (its program for .* is not installed|there is no program for)/);
  assert.equal(status, 1);
});

const [os, cpu] = [process.platform, process.arch];
test('from its second start on it needs no Node', () => {
  const folder = join(project, 'node_modules', `everytest-${os}-${cpu}/bin`);
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, 'everytest'), '#!/bin/sh\necho started\n');
  chmodSync(join(folder, 'everytest'), 0o755);
  const launcher = join(installed, 'bin/everytest');
  assert.match(readFileSync(launcher, 'utf8'), /^#!\/usr\/bin\/env node\n/);
  assert.equal(run(launcher).stdout, 'started\n');
  assert.deepEqual(readdirSync(join(installed, 'bin')), ['everytest']);
  const { stdout, stderr } = spawnSync(launcher, [], { env: { PATH: '/nowhere' }, encoding: 'utf8' });
  assert.equal(stdout, 'started\n', stderr);
  rmSync(join(folder, '..'), { recursive: true });
});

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
