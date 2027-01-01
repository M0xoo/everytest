// Machines that are folders of this one, each with a home directory of its own. One goes for good with a file `<name>.gone`.
// They have their ports in common, so an app with a fixed one has to run beside them, as SHARED_APP says.
// usage: node machines.mjs <folder> <name>…   writes machines.yml and everytest.lock, with the group `office`, to <folder>/given
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';

export function machines(folder, names) {
  const way = join(folder, 'way');
  const home = `${folder}/$1`;
  const lines = [
    '#!/bin/sh',
    `[ -e "${home}.gone" ] && { echo "$1 does not answer" >&2; exit 1; }`,
    `export HOME="${home}" XDG_CACHE_HOME="${home}/.cache" XDG_CONFIG_HOME="${home}/.config" SHARED_APP=1`,
    'exec sh -c "$2"',
  ];
  writeFileSync(way, lines.join('\n') + '\n', { mode: 0o755 });
  for (const name of names) {
    mkdirSync(join(folder, name));
    // It has the browsers this user has.
    for (const cache of ['Library/Caches/ms-playwright', '.cache/ms-playwright'].filter(cache => existsSync(join(homedir(), cache)))) {
      mkdirSync(join(folder, name, dirname(cache)), { recursive: true });
      symlinkSync(join(homedir(), cache), join(folder, name, cache));
    }
  }
  const programs = names.map(name => `${way} ${name}`).map(command => [command, { sha256: createHash('sha256').update(command).digest('hex') }]);
  return {
    'machines.yml': `office:\n  machines: { linux: [${names.join(', ')}] }\n  connection: { command: "${way} {name}" }\n`,
    'everytest.lock': JSON.stringify({ programs: Object.fromEntries(programs) }),
  };
}

if (process.argv[1]?.endsWith('machines.mjs')) {
  const [folder, ...names] = process.argv.slice(2);
  mkdirSync(join(folder, 'given'));
  for (const [name, content] of Object.entries(machines(folder, names))) writeFileSync(join(folder, 'given', name), content);
}
