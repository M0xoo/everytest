// Makes the npm packages out of the archives in target/dist: `node npm/build.mjs` writes target/dist/npm/*.tgz.
// `everytest` has the launcher and the types. The programs are other versions of the same package, one for each system
// (0.1.0-darwin-arm64), which it asks for as optional dependencies: one name to own and to publish.
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { root, systems, version } from '../scripts/release/workspace.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const dist = join(root, 'target/dist');
const out = join(dist, 'npm');
const release = version();
const main = JSON.parse(readFileSync(join(here, 'everytest/package.json'), 'utf8'));

function pack(name, manifest, fill) {
  const folder = join(out, name);
  mkdirSync(folder, { recursive: true });
  fill(folder);
  for (const file of ['LICENSE', 'NOTICE']) if (existsSync(join(root, file))) cpSync(join(root, file), join(folder, file));
  writeFileSync(join(folder, 'package.json'), `${JSON.stringify(manifest, null, 2)}\n`);
  execFileSync('npm', ['pack', '--silent', '--pack-destination', out], { cwd: folder, stdio: ['ignore', 'inherit', 'inherit'] });
  rmSync(folder, { recursive: true });
}

/** The types of Playwright, which our own build on, in one folder. */
function types(folder) {
  const from = (file) => join(here, 'node_modules', file);
  mkdirSync(folder);
  for (const file of ['types.d.ts', 'structs.d.ts', 'protocol.d.ts']) cpSync(from(`playwright-core/types/${file}`), join(folder, file));
  const test = readFileSync(from('playwright/types/test.d.ts'), 'utf8').replaceAll(`from 'playwright-core'`, `from './types'`);
  writeFileSync(join(folder, 'test.d.ts'), test);
  for (const file of ['LICENSE', 'NOTICE']) cpSync(from(`playwright/${file}`), join(folder, file));
}

rmSync(out, { recursive: true, force: true });
const optionalDependencies = {};
for (const [system, { os, cpu }] of Object.entries(systems)) {
  const archive = join(dist, `everytest-${system}.tar.gz`);
  if (!existsSync(archive)) {
    if (process.env.GITHUB_REF_TYPE === 'tag') throw new Error(`${archive} is missing`);
    console.error(`without ${system}: there is no ${archive}`);
    continue;
  }
  const { name, description, homepage, license, repository, bugs } = main;
  const own = `${release}-${os}-${cpu}`;
  optionalDependencies[`everytest-${os}-${cpu}`] = `npm:everytest@${own}`;
  const manifest = { name, version: own, description: `${description} The program for ${system}.`, homepage, license, repository, bugs };
  pack(`${os}-${cpu}`, { ...manifest, os: [os], cpu: [cpu], preferUnplugged: true }, (folder) => {
    mkdirSync(join(folder, 'bin'));
    execFileSync('tar', ['-xzf', archive, '--strip-components=1', '-C', join(folder, 'bin')]);
    for (const file of ['LICENSE', 'NOTICE']) rmSync(join(folder, 'bin', file), { force: true });
  });
}
pack('everytest', { ...main, version: release, optionalDependencies }, (folder) => {
  cpSync(join(here, 'everytest'), folder, { recursive: true });
  cpSync(join(root, 'README.md'), join(folder, 'README.md'));
  types(join(folder, 'types'));
});
