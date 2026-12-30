// Runs the command that a failure prints, as PowerShell and cmd read it: `node --test selftest/windows/command.mjs`.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join, resolve } from 'node:path';
import { after, test } from 'node:test';

const names = ["Ada's phone", 'phone,tablet'];
const project = mkdtempSync(join(tmpdir(), 'everytest-command-'));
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
