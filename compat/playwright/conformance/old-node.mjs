// What a project sees that uses a Node older than we need.
// usage: node old-node.mjs <everytest binary> <old node>   (with @playwright/test installed here)
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const [everytest, old] = process.argv.slice(2).map((path) => resolve(path));
const folder = mkdtempSync(join(tmpdir(), 'old-node-'));
symlinkSync(old, join(folder, 'node'));

const check = (name, environment = {}) => {
  const env = { ...process.env, NO_COLOR: '1', PATH: `${folder}:${process.env.PATH}`, ...environment };
  const options = { cwd: join(import.meta.dirname, 'cases', name), env, encoding: 'utf8', timeout: 60_000 };
  const { status, stdout, stderr } = spawnSync(everytest, ['check', '--no-session', '--reporter=list'], options);
  return { status, said: stdout + stderr };
};

const sentence = /this needs Node\.js 22\.15 or newer, and `node` is 20\.\d+\.\d+; name another one with EVERYTEST_NODE=/g;
const isComplaint = ({ status, said }) => status !== 0 && said.match(sentence)?.length === 1 && !said.includes('SyntaxError');
const expected = [
  ['what runs in Rust needs no Node', check('aliases'), ({ status }) => status === 0],
  ['a module of Node says so once', check('packed'), isComplaint],
  ['so does a suite that runs in Node', check('packed', { EVERYTEST_RUNTIME: 'node' }), isComplaint],
  ['another Node can be named', check('packed', { EVERYTEST_NODE: process.execPath }), ({ status }) => status === 0],
];
rmSync(folder, { recursive: true });
for (const [what, got, isRight] of expected) {
  console.log(`${isRight(got) ? '✓' : '✗'} ${what}${isRight(got) ? '' : `\n${got.said.slice(-1500)}`}`);
  if (!isRight(got)) process.exitCode = 1;
}
