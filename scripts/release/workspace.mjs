// What a release is made of, read from Cargo.toml: `workspace.mjs version`, `programs <system>`, `triple <name>`,
// `licenses <triple>`.
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const root = join(dirname(fileURLToPath(import.meta.url)), '../..');

/** Every system there is an archive for. `os` and `cpu` are what npm calls them. */
export const systems = {
  'macos-arm64': { triple: 'aarch64-apple-darwin', os: 'darwin', cpu: 'arm64' },
  'macos-x86_64': { triple: 'x86_64-apple-darwin', os: 'darwin', cpu: 'x64' },
  // Static, so that one program runs with glibc and with musl.
  'linux-arm64': { triple: 'aarch64-unknown-linux-musl', os: 'linux', cpu: 'arm64' },
  'linux-x86_64': { triple: 'x86_64-unknown-linux-musl', os: 'linux', cpu: 'x64' },
};

function metadata(...options) {
  const said = execFileSync('cargo', ['metadata', '--format-version=1', '--locked', ...options], {
    cwd: root,
    encoding: 'utf8',
    maxBuffer: 1 << 28,
  });
  return JSON.parse(said).packages;
}

export function version() {
  return metadata('--no-deps').find((one) => one.name === 'everytest').version;
}

/** `everytest` and the plugins that work on a system. */
export function programs(system) {
  return metadata('--no-deps')
    .filter((one) => one.targets.some((target) => target.kind.includes('bin')))
    .filter((one) => one.metadata?.everytest?.systems?.includes(system) ?? true)
    .map((one) => one.name)
    .sort();
}

/** The licenses of everything that is compiled in, each text once. */
export function licenses(triple) {
  const texts = new Map();
  for (const one of metadata('--filter-platform', triple).filter((one) => one.source)) {
    const folder = dirname(one.manifest_path);
    const files = readdirSync(folder, { withFileTypes: true }).filter(
      (file) => file.isFile() && /^(licen[sc]e|copying|notice|unlicense)/i.test(file.name),
    );
    const text = files.map((file) => readFileSync(join(folder, file.name), 'utf8').trim()).join('\n\n');
    const users = texts.get(text) ?? [];
    texts.set(text, [...users, `${one.name} ${one.version} (${one.license ?? 'see below'})`]);
  }
  return [...texts].map(([text, users]) => `${users.join('\n')}\n\n${text}\n`).join(`\n${'-'.repeat(80)}\n\n`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [what, given] = process.argv.slice(2);
  const answers = {
    version,
    programs: () => programs(given).join('\n'),
    triple: () => systems[given]?.triple ?? '',
    licenses: () => licenses(given),
  };
  console.log(answers[what]());
}
