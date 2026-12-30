// The packed `everytest`: its types, its launcher, and what it says when a program is missing. Needs `node npm/build.mjs`.
import assert from 'node:assert/strict';
import { execFile, spawnSync } from 'node:child_process';
import {
  chmodSync,
  cpSync,
  linkSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { promisify } from 'node:util';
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
  const folders = ['crates/app-sdk/src', ...['android', 'database', 'desktop', 'ios', 'kafka', 'mail', 'mongodb', 'rabbitmq', 'redis', 's3', 'terminal'].map((name) => `plugins/${name}/src`)];
  for (const folder of folders) {
    const files = readdirSync(join(root, folder), { recursive: true })
      .filter((file) => file.endsWith('.rs'))
      .map((file) => readFileSync(join(root, folder, file), 'utf8'));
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
/** A program that says `started`, for the launcher in a project to find. */
function program(modules) {
  const folder = join(modules, `everytest-${os}-${cpu}/bin`);
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, 'everytest'), '#!/bin/sh\necho started\n');
  chmodSync(join(folder, 'everytest'), 0o755);
  return () => rmSync(join(folder, '..'), { recursive: true });
}

const launcher = join(installed, 'bin/everytest');
const FOR_NODE = /^#!\/usr\/bin\/env node\n/;
const FOR_SH = /^#!\/bin\/sh\n/;

test('with more than one link to it, the launcher stays as it is', () => {
  const remove = program(join(project, 'node_modules'));
  linkSync(launcher, join(project, 'in-a-store'));
  assert.equal(run(launcher).stdout, 'started\n');
  assert.match(readFileSync(launcher, 'utf8'), FOR_NODE);
  rmSync(join(project, 'in-a-store'));
  remove();
});

test('many first starts at once all work, and from then on it needs no Node', async () => {
  const remove = program(join(project, 'node_modules'));
  const { gid, mode, uid } = statSync(launcher);
  const starts = Array.from({ length: 12 }, () => promisify(execFile)(launcher, { cwd: project }));
  for (const { stdout } of await Promise.all(starts)) assert.equal(stdout, 'started\n');
  assert.deepEqual(readdirSync(join(installed, 'bin')), ['everytest']);
  assert.match(readFileSync(launcher, 'utf8'), FOR_SH);
  const now = statSync(launcher);
  assert.deepEqual([now.gid, now.mode, now.uid], [gid, mode, uid]);
  const { stdout, stderr } = spawnSync(launcher, [], { env: { PATH: '/nowhere' }, encoding: 'utf8' });
  assert.equal(stdout, 'started\n', stderr);
  remove();
});

test('npm updates a launcher that has changed itself', () => {
  const shop = join(project, 'shop');
  mkdirSync(join(shop, 'next'), { recursive: true });
  writeFileSync(join(shop, 'package.json'), '{ "name": "shop", "private": true }');
  const npm = (...args) => {
    const { status, stderr } = spawnSync('npm', args, { cwd: shop, encoding: 'utf8' });
    assert.equal(status, 0, stderr);
  };
  const first = join(root, `target/dist/npm/everytest-${version()}.tgz`);
  spawnSync('tar', ['-xzf', first, '--strip-components=1', '-C', join(shop, 'next')]);
  const manifest = join(shop, 'next/package.json');
  writeFileSync(manifest, JSON.stringify({ ...JSON.parse(readFileSync(manifest, 'utf8')), version: '99.0.0' }));
  npm('pack', './next');
  for (const file of [first, './everytest-99.0.0.tgz']) {
    npm('install', '--omit=optional', '--no-audit', '--no-fund', file);
    const inside = join(shop, 'node_modules/everytest');
    assert.match(readFileSync(join(inside, 'bin/everytest'), 'utf8'), FOR_NODE);
    program(join(shop, 'node_modules'));
    for (let start = 0; start < 2; start++) {
      assert.equal(spawnSync(join(shop, 'node_modules/.bin/everytest'), { encoding: 'utf8' }).stdout, 'started\n');
    }
    assert.match(readFileSync(join(inside, 'bin/everytest'), 'utf8'), FOR_SH);
  }
  assert.equal(JSON.parse(readFileSync(join(shop, 'node_modules/everytest/package.json'), 'utf8')).version, '99.0.0');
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
