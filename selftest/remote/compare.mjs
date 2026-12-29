// Runs suites here and on another machine, and prints every test that ends differently or says something else, and every file
// that differs afterwards: in the project here, and in the project on the machine. That covers pictures, videos, traces,
// reports, what tests write, and what a server of theirs wrote down.
// usage: node compare.mjs <everytest binary> <machine> <folder with a config>…   (folders are named from the repository)
// THERE is a command that runs a line of shell on the machine, if it is not one for ssh.
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync } from 'node:fs';
import { basename, dirname, extname, join, relative, resolve } from 'node:path';

const [everytest, machine, ...folders] = process.argv.slice(2);
const repository = resolve(import.meta.dirname, '../..');
const plain = (text, project) => (text ?? '').replaceAll(project, '.').replace(/\d+(\.\d+)?\s?m?s\b/g, 'TIME').replaceAll('127.0.0.1', 'localhost').replace(/localhost:\d+/g, 'localhost');

async function run(command, args, cwd, env = {}) {
  const child = spawn(command, args, { cwd, env: { ...process.env, NO_COLOR: '1', ...env } });
  let said = '';
  for (const stream of [child.stdout, child.stderr]) stream.on('data', text => (said += text));
  const code = await new Promise(done => child.on('close', done));
  return { said, code };
}

/** What there is to compare of every run of every test, by its name. */
function outcomes(report, project) {
  const found = new Map();
  const visit = (suite, titles) => {
    for (const inner of suite.suites ?? []) visit(inner, [...titles, inner.title]);
    for (const spec of suite.specs ?? []) {
      for (const { projectName, results } of spec.tests) {
        for (const { retry, status, attachments, errors, stdout, stderr } of results) {
          const name = [projectName, ...titles, spec.title, `run ${retry + 1}`].filter(Boolean).join(' › ');
          const files = attachments.map(({ name, contentType, path }) => {
            const isHere = !path || (path.startsWith(project) && existsSync(path));
            return `${name} ${contentType} ${path ? basename(path) : ''}${isHere ? '' : ' (not here)'}`;
          });
          found.set(name, {
            status,
            errors: errors.map(error => plain(error.message, project)),
            files: files.sort(),
            stdout: plain(stdout.map(({ text }) => text).join(''), project),
            stderr: plain(stderr.map(({ text }) => text).join(''), project),
          });
        }
      }
    }
  };
  visit(report, []);
  return found;
}

const hash = content => createHash('sha256').update(content).digest('hex');

/** An archive of requests without its times. */
function requested(content) {
  const isTime = /^(startedDateTime|time|timings|_monotonicTime)$/;
  return JSON.stringify(JSON.parse(content, (key, value) => (isTime.test(key) ? undefined : value)), null, 1);
}

/** What a terminal showed: the same text can come in more or fewer pieces. */
function shown(content) {
  const [head, ...events] = content.trim().split('\n').map(line => JSON.parse(line));
  delete head.timestamp;
  const of = kind => events.filter(event => event[1] === kind).map(event => event[2]);
  return [JSON.stringify(head), ...of('r'), ...of('o').join('').split('\n')].join('\n');
}

/** A video has a head and pictures. How many depends on how long things took. */
function filmed(content) {
  const pictures = content.indexOf(Buffer.from([0x1f, 0x43, 0xb6, 0x75]));
  const isWhole = content.readUInt32BE(0) === 0x1a45dfa3 && pictures > 0 && content.includes(0xa3, pictures);
  return isWhole ? 'a video' : `a broken video of ${content.length} bytes`;
}

/** What a trace tells: its steps, its requests and which files it has. Pictures of the moment and times are its own. */
function traced(file, project) {
  const names = execFileSync('unzip', ['-Z1', file], { encoding: 'utf8' }).trim().split('\n');
  const lines = names.filter(name => /\.(trace|network)$/.test(name)).flatMap(name =>
    execFileSync('unzip', ['-p', file, name], { encoding: 'utf8', maxBuffer: 1 << 28 }).split('\n').filter(Boolean).map(JSON.parse));
  const steps = lines.filter(({ type }) => type === 'before').map(step => `${step.title ?? step.method} ${JSON.stringify(step.params ?? {})}`);
  const requests = lines.filter(({ type }) => type === 'resource-snapshot').map(({ snapshot: { request, response } }) =>
    `${request.method} ${request.url} ${request.postData?.text ?? ''} ${response.status}`);
  // A source is called by a hash of its path, which is another one there; what it says has to be the same.
  const kinds = [...new Set(names.filter(name => !name.startsWith('resources/')).map(name => {
    if (name.startsWith('screencast/')) return 'pictures of the page';
    return name.startsWith('src/') ? `source ${hash(execFileSync('unzip', ['-p', file, name], { maxBuffer: 1 << 28 }))}` : name;
  }))].sort();
  return plain([...kinds, ...steps, ...requests.sort()].join('\n'), project);
}

/** What every file of a project holds, as far as it is the same in every run. */
function files(folder, project) {
  const found = new Map();
  for (const item of readdirSync(folder, { recursive: true, withFileTypes: true })) {
    const path = join(item.parentPath, item.name);
    const name = relative(folder, path);
    if (!item.isFile() || /(^|\/)(\.git|\.everytest|node_modules)\//.test(name) || name === 'report.json') continue;
    const content = readFileSync(path);
    const isText = !content.includes(0);
    const dated = text => plain(text, project).replace(/\d{4}-\d\d-\d\dT[\d:.]+Z|\w{3}, \d\d \w{3} \d{4} [\d:]{8} GMT/g, 'DATE');
    const kind = extname(name);
    if (kind === '.webm') found.set(name, filmed(content));
    else if (kind === '.zip') found.set(name, traced(path, project));
    else if (kind === '.har') found.set(name, dated(requested(content.toString())));
    else if (kind === '.cast') found.set(name, dated(shown(content.toString())));
    // Its pictures are those of the `.cast`, each for as long as it was there.
    else if (kind === '.gif') found.set(name, `${content.subarray(0, 6)} ${content.readUInt16LE(6)}x${content.readUInt16LE(8)}, ${content.at(-1) === 0x3b ? 'whole' : 'cut off'}`);
    else if (isText) found.set(name, dated(content.toString()));
    else found.set(name, `${content.length} bytes ${hash(kind === '.pdf' ? content.toString('latin1').replace(/\(D:[^)]*\)/g, '') : content)}`);
  }
  return found;
}

/** Fetches the project as the run left it on the machine. */
function fetched(name, to) {
  const there = process.env.THERE?.split(' ') ?? ['ssh', machine.replace('ssh://', '')];
  const line = command => execFileSync(there[0], [...there.slice(1), `cd "$(ls -td ~/everytest/*/'${name}' | head -1)" && ${command}`], { maxBuffer: 1 << 30 });
  mkdirSync(to);
  execFileSync('tar', ['-xf', '-', '-C', to], { input: line('tar -cf - --exclude=./node_modules .') });
  return line('pwd -P').toString().trim();
}

function differing(title, one, other) {
  let count = 0;
  for (const name of new Set([...one.keys(), ...other.keys()])) {
    const [a, b] = [one.get(name) ?? 'nothing', other.get(name) ?? 'nothing'];
    if (a === b) continue;
    count++;
    const [left, right] = [a.split('\n'), b.split('\n')];
    const at = left.findIndex((line, index) => line !== right[index]);
    const index = at < 0 ? left.length : at;
    console.log(`${title}: ${name}\n    here:  ${left[index]?.slice(0, 300)}\n    there: ${right[index]?.slice(0, 300)}`);
  }
  return count;
}

let differences = 0;
for (const folder of folders) {
  const all = realpathSync(mkdtempSync('/tmp/et-compare-'));
  const sides = [];
  for (const [side, on] of [['here', ['--no-session']], ['there', ['--on', machine]]]) {
    const project = join(all, side, basename(folder));
    mkdirSync(dirname(project));
    cpSync(join(repository, folder), project, { recursive: true, filter: path => basename(path) !== 'node_modules' });
    await run('git', ['init', '-q'], project);
    const began = performance.now();
    const { said, code } = await run(everytest, ['check', ...on, '--reporter=json'], project, { PLAYWRIGHT_JSON_OUTPUT_NAME: 'report.json' });
    const seconds = ((performance.now() - began) / 1000).toFixed(1);
    const report = join(project, 'report.json');
    if (!existsSync(report)) console.log(`${folder} ${side}: no report\n${said}`);
    sides.push({ project, code, seconds, breaks: said.split('is lost').length - 1, found: existsSync(report) ? outcomes(JSON.parse(readFileSync(report, 'utf8')), project) : new Map() });
  }
  const [here, there] = sides;
  const names = new Set([...here.found.keys(), ...there.found.keys()]);
  let different = here.code !== there.code || !names.size ? 1 : 0;
  for (const name of names) {
    const [one, other] = [here.found.get(name), there.found.get(name)];
    if (JSON.stringify(one) === JSON.stringify(other)) continue;
    different++;
    console.log(`${name}`);
    for (const key of ['status', 'errors', 'files', 'stdout', 'stderr']) {
      const [a, b] = [one, other].map(result => JSON.stringify(result?.[key]));
      if (a !== b) console.log(`    ${key} here:  ${a}\n    ${key} there: ${b}`);
    }
  }
  const mine = files(here.project, here.project);
  const back = files(there.project, there.project);
  const copy = join(all, 'machine');
  const left = files(copy, fetched(basename(folder), copy));
  for (const name of mine.keys()) {
    // What tests write next to their results stays there if Git ignores it.
    if (back.has(name) || !left.has(name) || /^(test-results|playwright-report)\//.test(name)) continue;
    if ((await run('git', ['check-ignore', '-q', name], there.project)).code) continue;
    console.log(`stays on the machine, as Git ignores it: ${name}`);
    back.set(name, left.get(name));
  }
  different += differing('file that came back', mine, back);
  different += differing('file on the machine', mine, left);
  const passed = [...here.found.values()].filter(({ status }) => status === 'passed').length;
  console.log(`${folder}: ${names.size} runs, ${mine.size} files, ${passed} passed here, ${different} differences, exit codes ${here.code} and ${there.code}, ${here.seconds} s and ${there.seconds} s, connection lost ${there.breaks} times`);
  differences += different;
  rmSync(all, { recursive: true });
}
process.exitCode = differences ? 1 : 0;
