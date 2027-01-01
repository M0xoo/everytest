// Runs suites here and on another machine, and prints every test that ends differently or says something else, and every file
// that differs afterwards: in the project here, and in the project on the machine. That covers pictures, videos, traces,
// reports, what tests write, and what a server of theirs wrote down.
// usage: node compare.mjs <everytest binary> <machine> <folder with a config>…   (folders are named from the repository)
// THERE is a command that runs a line of shell on the machine, if it is not one for ssh.
// With MACHINES, a folder that machines.mjs wrote, the suites are shared between all machines in it. Then only what comes back is
// compared, as no machine has everything.
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, globSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync } from 'node:fs';
import { connect } from 'node:net';
import { basename, dirname, extname, join, relative, resolve } from 'node:path';
import { filmed } from './film.mjs';

const [everytest, machine, ...folders] = process.argv.slice(2);
const { MACHINES } = process.env;
const several = MACHINES ? ['--workers', '1', '--machines', readFileSync(join(MACHINES, 'machines.yml'), 'utf8').split('\n').find(line => line.includes('linux:')).split(',').length] : [];
const repository = resolve(import.meta.dirname, '../..');
const plain = (text, ...projects) => projects.reduce((text, project) => text.replaceAll(project, '.'), text ?? '').replace(/\d+(\.\d+)?\s?m?s\b/g, 'TIME').replaceAll('127.0.0.1', 'localhost').replace(/localhost:\d+/g, 'localhost');

/** A suite takes about a minute. One that stands still says where, and does not use up the time of the whole job. */
const LIMIT = 5 * 60_000;

async function run(command, args, cwd, env = {}) {
  const child = spawn(command, args, { cwd, env: { ...process.env, NO_COLOR: '1', ...env } });
  let said = '';
  for (const stream of [child.stdout, child.stderr]) stream.on('data', text => (said += text));
  const over = new Promise(done => child.on('close', done));
  const limit = setTimeout(() => {
    const running = execFileSync('ps', ['-axww', '-o', 'pid,ppid,etime,command'], { encoding: 'utf8', maxBuffer: 1 << 28 }).split('\n');
    // Not the many processes that a browser has.
    const ours = running.filter(line => /everytest|worker\.mjs|ssh/.test(line) && !line.includes('--type=')).map(line => line.slice(0, 300));
    // The tests that are missing in what it said are those that did not end.
    console.log(`stands still after ${LIMIT / 1000} s: ${command} ${args.join(' ')}\nwhat runs:\n${ours.join('\n')}\nwhat it said:\n${said}`);
    child.kill();
    process.exit(1);
  }, LIMIT);
  const code = await over;
  clearTimeout(limit);
  return { said, code };
}

/** Without what a call says once the test's time is up: it has a moment for that, and a busy machine may miss it. */
function inTime(errors) {
  const last = errors.findIndex(error => error.startsWith('Test timeout of '));
  return last < 0 ? errors : errors.slice(0, last + 1);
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
            errors: inTime(errors.map(error => plain(error.message, project))),
            files: files.sort(),
            // Where a test that ran out of time was in its work is chance.
            late: errors.some(({ message }) => message?.includes('Test timeout of ')) ? attachments.flatMap(({ path }) => (path ? [`${relative(project, path).split('/').slice(0, 2).join('/')}/`] : [])) : undefined,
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

/** An archive of requests without its times and ports. */
function requested(content) {
  const isTime = /^(startedDateTime|time|timings|pageTimings|_monotonicTime|_?serverPort)$/;
  return JSON.stringify(JSON.parse(content, (key, value) => (isTime.test(key) ? undefined : value)), null, 1);
}

/** What a terminal showed: the same text can come in more or fewer pieces. */
function shown(content) {
  const [head, ...events] = content.trim().split('\n').map(line => JSON.parse(line));
  delete head.timestamp;
  const of = kind => events.filter(event => event[1] === kind).map(event => event[2]);
  return [JSON.stringify(head), ...of('r'), ...of('o').join('').split('\n')].join('\n');
}

/** What a trace tells: its steps, its requests and which files it has. Pictures of the moment and times are its own. */
function traced(file, projects) {
  const names = execFileSync('unzip', ['-Z1', file], { encoding: 'utf8' }).trim().split('\n');
  const lines = names.filter(name => /\.(trace|network)$/.test(name)).flatMap(name =>
    execFileSync('unzip', ['-p', file, name], { encoding: 'utf8', maxBuffer: 1 << 28 }).split('\n').filter(Boolean).map(JSON.parse));
  const steps = lines.filter(({ type }) => type === 'before').map(step => `${step.title ?? step.method} ${JSON.stringify(step.params ?? {})}`);
  const requests = lines.filter(({ type }) => type === 'resource-snapshot').map(({ snapshot: { request, response } }) =>
    `${request.method} ${request.url} ${request.postData?.text ?? ''} ${response.status}`);
  // A source is called by a hash of its path, which is another one there; what it says has to be the same.
  const kinds = names.filter(name => !/^(resources|screencast)\//.test(name)).map(name =>
    name.startsWith('src/') ? `source ${hash(execFileSync('unzip', ['-p', file, name], { maxBuffer: 1 << 28 }))}` : name).sort();
  return plain([...kinds, ...steps, ...requests.sort()].join('\n'), ...projects);
}

/** What every file of a project holds, as far as it is the same in every run. `projects`: where the project was, by its paths. */
function files(folder, ...projects) {
  const found = new Map();
  for (const item of readdirSync(folder, { recursive: true, withFileTypes: true })) {
    const path = join(item.parentPath, item.name);
    const name = relative(folder, path);
    if (!item.isFile() || /(^|\/)(\.git|\.everytest|node_modules)\//.test(name) || name === 'report.json') continue;
    const content = readFileSync(path);
    const isText = !content.includes(0);
    const dated = text => plain(text, ...projects).replace(/\d{4}-\d\d-\d\dT[\d:.]+Z|\w{3}, \d\d \w{3} \d{4} [\d:]{8} GMT/g, 'DATE');
    const kind = extname(name);
    if (kind === '.webm') found.set(name, filmed(content));
    else if (kind === '.zip') found.set(name, traced(path, projects));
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
  // A Mac's tar leaves at the end of the archive, before it was given the padding that follows.
  execFileSync('sh', ['-c', 'tar -xf - -C "$0" && cat > /dev/null', to], { input: line('tar -cf - --exclude=./node_modules .') });
  return line('pwd -P').toString().trim();
}

/** What differs between two sides, by name, and how. */
function differing(one, other, describe) {
  const found = new Map();
  for (const name of new Set([...one.keys(), ...other.keys()])) {
    const [a, b] = [one.get(name), other.get(name)];
    if (JSON.stringify(a) !== JSON.stringify(b)) found.set(name, describe(a, b));
  }
  return found;
}

function results(one, other) {
  const lines = ['status', 'errors', 'files', 'stdout', 'stderr'].flatMap(key => {
    const [a, b] = [one, other].map(result => JSON.stringify(result?.[key]));
    return a === b ? [] : [`    ${key} here:  ${a}`, `    ${key} there: ${b}`];
  });
  return lines.join('\n');
}

function contents(one = 'nothing', other = 'nothing') {
  const [left, right] = [one.split('\n'), other.split('\n')];
  const at = left.findIndex((line, index) => line !== right[index]);
  const index = at < 0 ? left.length : at;
  return `    here:  ${left[index]?.slice(0, 300)}\n    there: ${right[index]?.slice(0, 300)}`;
}

/** The app under test, for machines that have their ports in common. */
async function started(project) {
  const app = spawn('node', ['server.mjs'], { cwd: project, stdio: 'inherit' });
  const port = Number(readFileSync(globSync(join(project, '*.config.ts'))[0], 'utf8').match(/127\.0\.0\.1:(\d+)/)[1]);
  const answers = () => new Promise(done => {
    const socket = connect(port, '127.0.0.1', () => done(!!socket.end())).on('error', () => done(false));
  });
  while (!(await answers())) await new Promise(done => setTimeout(done, 50));
  return app;
}

/** Runs the suite in a copy of `folder`, called `side`. */
async function checked(folder, all, side, on) {
  const project = join(all, side, basename(folder));
  mkdirSync(dirname(project));
  cpSync(join(repository, folder), project, { recursive: true, filter: path => basename(path) !== 'node_modules' });
  if (MACHINES) cpSync(MACHINES, project, { recursive: true });
  await run('git', ['init', '-q'], project);
  const app = MACHINES && side === 'there' && existsSync(join(project, 'server.mjs')) && (await started(project));
  const began = performance.now();
  const { said, code } = await run(everytest, ['check', ...on, '--reporter=list,json'], project, { PLAYWRIGHT_JSON_OUTPUT_NAME: 'report.json' });
  const seconds = ((performance.now() - began) / 1000).toFixed(1);
  if (app) app.kill();
  const report = join(project, 'report.json');
  if (!existsSync(report)) console.log(`${folder} ${side}: no report\n${said}`);
  const found = existsSync(report) ? outcomes(JSON.parse(readFileSync(report, 'utf8')), project) : new Map();
  return { project, said, code, seconds, breaks: said.split('is lost').length - 1, found };
}

let differences = 0;
for (const folder of folders) {
  const all = realpathSync(mkdtempSync('/tmp/et-compare-'));
  const here = await checked(folder, all, 'here', ['--no-session']);
  const there = await checked(folder, all, 'there', ['--on', machine, ...several]);
  const gone = MACHINES ? there.said.split('\n').filter(line => / is gone: /.test(line) && !existsSync(join(dirname(MACHINES), `${line.match(/(\S+) is gone: /)[1]}.gone`))) : [];
  for (const line of gone) console.log(`did not take part to the end: ${line}`);
  const copy = join(all, 'machine');
  const places = MACHINES ? globSync(join(dirname(MACHINES), '*/everytest/*', basename(folder))) : [fetched(basename(folder), copy)];
  const mine = files(here.project, here.project);
  // Traces keep the paths of the machine.
  const back = files(there.project, there.project, ...places);
  const left = MACHINES ? new Map(mine) : files(copy, ...places);
  // Only what was there before the run: what tests write has to be there too.
  const wasThere = name => existsSync(join(repository, folder, name));
  for (const name of [...mine.keys()].filter(name => !left.has(name) && wasThere(name))) {
    if ((await run('git', ['check-ignore', '-q', name], there.project)).code) continue;
    console.log(`is not sent, as Git ignores it: ${name}`);
    left.set(name, mine.get(name));
  }
  for (const name of mine.keys()) {
    // What tests write next to their results stays there if Git ignores it.
    if (back.has(name) || !left.has(name) || /^(test-results|playwright-report)\//.test(name)) continue;
    if ((await run('git', ['check-ignore', '-q', name], there.project)).code) continue;
    console.log(`stays on the machine, as Git ignores it: ${name}`);
    back.set(name, left.get(name));
  }
  if (MACHINES) {
    // The app hears all machines at once, so in another order.
    const lines = content => content?.split('\n').sort().join('\n');
    if (lines(back.get('heard.log')) === lines(mine.get('heard.log'))) back.set('heard.log', mine.get('heard.log'));
  }
  const late = new Set();
  for (const [name, { late: folders }] of [...here.found, ...there.found]) {
    if (!folders) continue;
    console.log(`ran out of time, so its files are not compared: ${name}`);
    for (const folder of folders) late.add(folder);
    for (const { found } of [here, there]) if (found.has(name)) Object.assign(found.get(name), { files: [], late: undefined });
  }
  for (const some of [mine, back, left]) for (const name of some.keys()) if ([...late].some(folder => name.startsWith(folder))) some.delete(name);
  const kinds = {
    run: differing(here.found, there.found, results),
    'file that came back': differing(mine, back, contents),
    'file on the machine': differing(mine, left, contents),
  };
  // What is not even the same in two runs here says nothing about the machine.
  const isAny = Object.values(kinds).some(found => found.size);
  const again = isAny ? await checked(folder, all, 'again', ['--no-session']) : here;
  // One that did not even begin says nothing.
  const shaky = new Set(!again.found.size ? [] : [
    ...differing(here.found, again.found, results).keys(),
    ...(isAny ? differing(mine, files(again.project, again.project), contents).keys() : []),
  ]);
  if (MACHINES && kinds.run.size) {
    // What a test says may depend on those before it in its worker, of which other machines run some.
    const titles = [...kinds.run.keys()].map(name => name.split(' › ').at(-2).replace(/[^\w ]/g, '.'));
    const alone = await checked(folder, all, 'alone', ['--no-session', '--grep', titles.join('|')]);
    for (const name of kinds.run.keys()) if (alone.found.has(name) && JSON.stringify(alone.found.get(name)) === JSON.stringify(there.found.get(name))) shaky.add(name);
  }
  let different = gone.length;
  for (const [kind, found] of Object.entries(kinds)) {
    for (const [name, how] of found) {
      if (!shaky.has(name)) different++;
      console.log(`${shaky.has(name) ? 'differs here as well, ' : ''}${kind}: ${name}\n${how}`);
    }
  }
  if (!here.found.size || !again.found.size || (here.code !== there.code && here.code === again.code)) different++;
  if (different) console.log(`what it said there:\n${there.said}`);
  const passed = [...here.found.values()].filter(({ status }) => status === 'passed').length;
  console.log(`${folder}: ${here.found.size} runs, ${mine.size} files, ${passed} passed here, ${different} differences, ${shaky.size} shaky, exit codes ${here.code} and ${there.code}, ${here.seconds} s and ${there.seconds} s, connection lost ${there.breaks} times`);
  differences += different;
  rmSync(all, { recursive: true });
}
process.exitCode = differences ? 1 : 0;
