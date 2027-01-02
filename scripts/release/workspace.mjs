// What a release is made of, read from Cargo.toml: `workspace.mjs version`, `programs <system>`, `triple <name>`,
// `licenses <triple> [<Cargo.toml>]`, `notes <version>` from CHANGELOG.md, and `matrix`.
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const root = join(dirname(fileURLToPath(import.meta.url)), '../..');

/**
 * Every system there is an archive for. `os` and `cpu` are what npm calls them; on GitHub, `builder` builds the programs and
 * `runner` tries them.
 */
export const systems = {
  'macos-arm64': { triple: 'aarch64-apple-darwin', os: 'darwin', cpu: 'arm64', builder: 'macos-15', runner: 'macos-15' },
  'macos-x86_64': { triple: 'x86_64-apple-darwin', os: 'darwin', cpu: 'x64', builder: 'macos-15', runner: 'macos-15-intel' },
  // Static, so that one program runs with glibc and with musl.
  'linux-arm64': { triple: 'aarch64-unknown-linux-musl', os: 'linux', cpu: 'arm64', builder: 'ubuntu-latest', runner: 'ubuntu-24.04-arm' },
  'linux-x86_64': { triple: 'x86_64-unknown-linux-musl', os: 'linux', cpu: 'x64', builder: 'ubuntu-latest', runner: 'ubuntu-latest' },
  'windows-arm64': { triple: 'aarch64-pc-windows-msvc', os: 'win32', cpu: 'arm64', builder: 'windows-2025', runner: 'windows-11-arm' },
  'windows-x86_64': { triple: 'x86_64-pc-windows-msvc', os: 'win32', cpu: 'x64', builder: 'windows-2025', runner: 'windows-2025' },
};

/** The jobs of release.yml, one for each system, or only for those that are not of one kind such as `macos`. */
export function matrix(without) {
  const include = Object.entries(systems).map(([system, { builder, runner }]) => ({ system, builder, runner }));
  return JSON.stringify({ include: include.filter(({ system }) => system.split('-')[0] !== without) });
}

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
    .filter((one) => one.metadata?.everytest?.systems?.includes(system) ?? true)
    .flatMap((one) => one.targets.filter((target) => target.kind.includes('bin')).map((target) => target.name))
    .sort();
}

/** The files in a folder that say what is allowed. */
function legal(folder, names = /^(licen[sc]e|copying|notice|unlicense|third.party.notices)/i) {
  const files = readdirSync(folder, { withFileTypes: true }).filter((file) => file.isFile() && names.test(file.name));
  return files.map((file) => join(folder, file.name));
}

/** Those of a crate. One that comes from a repository can have them at the top of it, and those of its fonts beside them. */
function legalOf({ manifest_path, source }) {
  let folder = dirname(manifest_path);
  if (!source.startsWith('git+')) return legal(folder);
  const assets = join(folder, 'assets');
  const ofFonts = existsSync(assets) ? legal(assets, /-licen[sc]e\b/i) : [];
  while (!legal(folder).length && !existsSync(join(folder, '.git'))) folder = dirname(folder);
  return [...legal(folder), ...ofFonts];
}

/** The licenses of everything that is compiled in, each text once. */
export function licenses(triple, manifest = 'Cargo.toml') {
  const texts = new Map();
  for (const one of metadata('--manifest-path', manifest, '--filter-platform', triple).filter((one) => one.source)) {
    const text = legalOf(one).map((file) => readFileSync(file, 'utf8').trim()).join('\n\n');
    const users = texts.get(text) ?? [];
    texts.set(text, [...users, `${one.name} ${one.version} (${one.license ?? 'see below'})`]);
  }
  return [...texts].map(([text, users]) => `${users.join('\n')}\n\n${text}\n`).join(`\n${'-'.repeat(80)}\n\n`);
}

const INSTALL = `## Install or update

\`\`\`sh
curl -fsSL https://everytest.dev/install.sh | sh
\`\`\`

On Windows, in PowerShell:

\`\`\`powershell
irm https://everytest.dev/install.ps1 | iex
\`\`\`

or, in a project with a \`package.json\`, \`npm i -D everytest\`.`;

/** What CHANGELOG.md says about a version, and how to get it. */
export function notes(release) {
  const sections = readFileSync(join(root, 'CHANGELOG.md'), 'utf8').split(/^## /m);
  const section = sections.find((one) => one.startsWith(`[${release}]`));
  const text = section?.slice(section.indexOf('\n')).replace(/^\[.*\]: .*$/gm, '').trim();
  if (!text) throw new Error(`CHANGELOG.md says nothing about ${release}: it needs a section "## [${release}] - <date>"`);
  return `${text}\n\n${INSTALL}`;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [what, given, also] = process.argv.slice(2);
  const answers = {
    version,
    programs: () => programs(given).join('\n'),
    triple: () => systems[given]?.triple ?? '',
    licenses: () => licenses(given, also),
    notes: () => notes(given),
    matrix: () => matrix(given),
  };
  console.log(answers[what]());
}
