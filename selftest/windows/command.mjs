// EveryTest in PowerShell and cmd: the command that a failure prints, and the end of a run. `node --test selftest/windows/command.mjs`.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join, resolve } from 'node:path';
import { after, test } from 'node:test';
import { setTimeout } from 'node:timers/promises';

const names = ["Ada's phone", 'phone,tablet'];
// Its long name, which PowerShell makes of a short one such as RUNNER~1: a session belongs to the name of a folder.
const project = realpathSync.native(mkdtempSync(join(tmpdir(), 'everytest-command-')));
after(() => rmSync(project, { recursive: true, force: true, maxRetries: 5 }));
mkdirSync(join(project, 'my tests'));
writeFileSync(join(project, 'my tests/fails.spec.ts'), "import { test, expect } from 'everytest';\ntest('adds wrongly', () => { expect(1 + 1).toBe(3); });\n");
writeFileSync(join(project, 'my config.ts'), `import { defineConfig } from 'everytest';
export default defineConfig({ testDir: 'my tests', projects: ${JSON.stringify([...names, 'desk'].map((name) => ({ name })))} });\n`);

const env = { ...process.env, CI: '1' };
const path = Object.keys(env).find((name) => name.toLowerCase() === 'path');
env[path] = resolve(import.meta.dirname, '../../target/release') + delimiter + env[path];
const run = (program, args, more = {}) => {
  const { stdout, stderr, status, error } = spawnSync(program, args, { cwd: project, env, encoding: 'utf8', ...more });
  assert.ifError(error);
  return { said: stdout + stderr, status };
};
const encoded = (command) => Buffer.from(`${command}; exit $LASTEXITCODE`, 'utf16le').toString('base64');
const shells = {
  powershell: (command) => run('powershell', ['-NoProfile', '-NonInteractive', '-EncodedCommand', encoded(command)]),
  pwsh: (command) => run('pwsh', ['-NoProfile', '-NonInteractive', '-EncodedCommand', encoded(command)]),
  cmd: (command) => run('cmd', ['/d', '/s', '/c', `"${command}"`], { windowsVerbatimArguments: true }),
};

for (const name of names) {
  for (const [shell, type] of Object.entries(shells)) {
    test(`${shell} runs the printed command for the project ${name}`, () => {
      const { said } = run('everytest', ['check', '--config', 'my config.ts', '--project', name]);
      const [, command] = said.match(/Run it again: (everytest check .+)/) ?? assert.fail(said);
      assert.ok(command.includes('my config.ts') && command.includes(name), command);
      const again = type(command.trimEnd());
      assert.match(again.said, /adds wrongly[^]*1 failed/, `${command}\n${again.said}`);
      assert.ok(again.said.includes(command.trimEnd()), `${command}\n${again.said}`);
      assert.equal(again.status, 1);
    });
  }
}

for (const shell of ['powershell', 'pwsh', 'cmd']) {
  test(`${shell} ends with the run, also when that leaves a session`, { timeout: 120_000 }, async () => {
    const { CI, ...outside } = env;
    const command = shell === 'cmd' ? ['/d', '/c'] : ['-NoProfile', '-NonInteractive', '-Command'];
    const child = spawn(shell, [...command, 'everytest check --pass-with-no-tests --grep nothing'], { cwd: project, env: outside });
    let said = '';
    for (const output of [child.stdout, child.stderr]) output.on('data', (data) => (said += data));
    const closed = once(child, 'close').then(() => true);
    await once(child, 'exit');
    const isClosed = await Promise.race([closed, setTimeout(10_000, false, { ref: false })]);
    const stopped = run('everytest', ['stop'], { env: outside }).said;
    assert.ok(isClosed, `its output is still open: ${said}`);
    assert.match(stopped, /stopped 1 session/);
  });
}
