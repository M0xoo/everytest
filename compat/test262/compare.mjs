// Runs the tests of JavaScript itself in Rust. Each has to end as in Node, or be handed to Node: `node compare.mjs everytest [folder...]`.
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const COMMIT = '3bdf15a6e251c469fea90cc613486b84272785a7';
const SHA256 = '85e9e9fecb4ccfcb45271d563a928643750b6b6a556a97d8571f934999956dd6';
const BUILT_INS = [
  ...['Array', 'BigInt', 'Boolean', 'Date', 'Error', 'JSON', 'Map', 'Math', 'Number', 'Object', 'RegExp', 'Set', 'String', 'Symbol'],
  ...['WeakMap', 'WeakSet', 'decodeURI', 'decodeURIComponent', 'encodeURIComponent', 'parseFloat', 'parseInt'],
].map((name) => `built-ins/${name}`);
/** Not those about modules and scripts, as a test is neither. */
const LANGUAGE = [
  ...['arguments-object', 'asi', 'block-scope', 'comments', 'computed-property-names', 'destructuring', 'expressions', 'function-code'],
  ...['identifier-resolution', 'identifiers', 'keywords', 'line-terminators', 'literals', 'punctuators', 'reserved-words'],
  ...['rest-parameters', 'statementList', 'statements', 'types', 'white-space'],
].map((name) => `language/${name}`);
const FOLDERS = [...BUILT_INS, ...LANGUAGE];
/** Other files would need more of Test262 than `harness.ts` has. */
const INCLUDES = ['assert.js', 'compareArray.js', 'sta.js'];
const FLAGS = ['async', 'CanBlockIsFalse', 'module', 'noStrict', 'raw'];
const NAMES = { sameValue: 'sameValue', notSameValue: 'notSameValue', compareArray: 'sameItems', throws: 'throws' };

const here = import.meta.dirname;
const [program, ...asked] = process.argv.slice(2);
const cache = resolve(here, '../../target/test262');
const run = join(cache, `run-${process.pid}`);

function download() {
  const folder = join(cache, COMMIT);
  if (existsSync(folder)) return folder;
  mkdirSync(cache, { recursive: true });
  const file = join(cache, `${COMMIT}.tar.gz`);
  execFileSync('curl', ['-fsSL', '--retry', '3', '-o', file, `https://codeload.github.com/tc39/test262/tar.gz/${COMMIT}`]);
  const sha256 = createHash('sha256').update(readFileSync(file)).digest('hex');
  if (sha256 !== SHA256) throw new Error(`Test262 has the checksum ${sha256}`);
  mkdirSync(`${folder}.new`, { recursive: true });
  execFileSync('tar', ['-xzf', file, '-C', `${folder}.new`, '--strip-components', '1']);
  renameSync(`${folder}.new`, folder);
  return folder;
}

/** The list `key` at the top of a test, in either of the two ways to write it. */
function listed(about, key) {
  const [, inline, below = ''] = new RegExp(`^${key}: *(?:\\[(.*)\\])?((?:\\n +- .*)*)`, 'm').exec(about) ?? [];
  return (inline?.split(',') ?? below.split('\n').map((line) => line.replace(/^ +- /, ''))).map((name) => name.trim()).filter(Boolean);
}

/** The test as one of ours, or nothing if it is about something that tests do not do. */
function translated(source) {
  const [head, about = ''] = /\/\*---([\s\S]*?)---\*\//.exec(source) ?? [''];
  const isOther = /^negative:/m.test(about) || listed(about, 'flags').some((flag) => FLAGS.includes(flag));
  if (isOther || listed(about, 'includes').some((name) => !INCLUDES.includes(name)) || /\$262|\beval\(|\bFunction\(/.test(source)) return;
  const body = source.replace(head, '').replace(/\bassert\.(\w+)\(/g, (call, name) => (NAMES[name] ? `${NAMES[name]}(` : call));
  return body.replace(/\bassert\(/g, 'isTrue(');
}

const root = join(download(), 'test');
const files = [];
rmSync(run, { recursive: true, force: true });
mkdirSync(join(run, 'tests'), { recursive: true });
writeFileSync(join(run, 'package.json'), '{ "type": "module" }');
cpSync(join(here, 'harness.ts'), join(run, 'tests/harness.ts'));
for (const folder of asked.length ? asked : FOLDERS) {
  for (const name of readdirSync(join(root, folder), { recursive: true }).sort()) {
    if (!name.endsWith('.js') || name.includes('_FIXTURE')) continue;
    const code = translated(readFileSync(join(root, folder, name), 'utf8'));
    if (code === undefined) continue;
    const number = files.push(`${folder}/${name}`.replaceAll('\\', '/')) - 1;
    const names = 'Test262Error, compareArray, isTrue, notSameValue, sameItems, sameValue, throws';
    const spec = `import { test } from 'everytest';\nimport { ${names} } from './harness';\ntest('${number}', () => {\n${code}\n});\n`;
    writeFileSync(join(run, `tests/t${number}.spec.js`), spec);
  }
}

const specOf = (at) => join(run, `tests/t${at}.spec.js`);

/** What the tests that are there say in `runtime`, by number. Nothing is said about those that pass. */
function check(runtime) {
  const env = { ...process.env, EVERYTEST_RUNTIME: runtime, CI: '1' };
  const options = { cwd: run, env, encoding: 'utf8', maxBuffer: 2 ** 30 };
  const { error, stdout, stderr } = spawnSync(resolve(program), ['check', '--no-session', '--reporter', 'json'], options);
  if (error) throw error;
  // Those that cannot be read are told before anything runs, and then nothing runs.
  const unread = [...stderr.matchAll(/✗ tests\/t(\d+)\.spec\.js could not be loaded/g)].map(([, at]) => at);
  if (unread.length) return { unread };
  if (!stdout.startsWith('{')) throw new Error(`no report\n${stderr.slice(-2000)}`);
  const said = new Map();
  const visit = ({ suites = [], specs = [] }) => {
    suites.forEach(visit);
    for (const { title, tests } of specs) {
      const { status, error } = tests[0].results[0] ?? {};
      said.set(title, status === 'passed' ? undefined : (error?.message ?? 'did not run').replace(/\u001b\[\d+m/g, '').split('\n')[0]);
    }
  };
  visit(JSON.parse(stdout));
  return { said };
}

/** How each file ends in Rust: `ok`, `node` if Node has to run it, or what is wrong. */
const ends = files.map(() => 'got lost');
const isOther = (end) => end !== 'ok' && end !== 'node';
/** Leaves out those that `runtime` cannot read, which end as `unreadable`, and tells what the others say. */
function checkAll(runtime, unreadable) {
  for (;;) {
    const { unread, said } = check(runtime);
    if (said) return said;
    for (const at of unread) {
      ends[at] = unreadable;
      rmSync(specOf(at));
    }
  }
}
for (const [at, message = 'ok'] of checkAll('native', 'node')) ends[at] = message.includes('is not supported by EveryTest yet') ? 'node' : message;
// Some fail in Node too, as a test is not a script.
ends.forEach((end, at) => isOther(end) || rmSync(specOf(at), { force: true }));
if (ends.some(isOther)) for (const [at, message] of checkAll('node', 'the same')) if (message) ends[at] = 'the same';
rmSync(run, { recursive: true, force: true });

const all = files.map((file, at) => [file, ends[at]]).filter(([, end]) => end !== 'the same');
const isHere = all.filter(([, end]) => end === 'ok').length;
const others = all.filter(([, end]) => isOther(end));
console.log(`${all.length} tests of JavaScript: ${isHere} pass in Rust, ${all.length - isHere - others.length} are for Node, ${others.length} end otherwise`);
if (process.env.EVERYTEST_ENDS) writeFileSync(process.env.EVERYTEST_ENDS, JSON.stringify(Object.fromEntries(all), undefined, 1));
if (!asked.length) {
  const [least, ...known] = readFileSync(join(here, 'known.txt'), 'utf8').split('\n').filter((line) => line && !line.startsWith('#'));
  const fresh = others.filter(([file]) => !known.includes(file));
  const mended = known.filter((file) => !others.some(([other]) => other === file));
  for (const [file, end] of fresh) console.log(`  ${file}: ${end}`);
  for (const file of mended) console.log(`  ${file}: is in known.txt, but ends as in Node`);
  if (isHere < Number(least)) console.log(`  fewer than ${least} pass in Rust`);
  process.exitCode = fresh.length || mended.length || isHere < Number(least) ? 1 : 0;
}
