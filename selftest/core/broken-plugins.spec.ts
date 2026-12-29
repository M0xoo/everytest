// A plugin is a program of somebody else. Whatever it does, a test fails with the reason, and the other tests run.
import { execFileSync } from 'node:child_process';
import { chmodSync, existsSync, writeFileSync } from 'node:fs';
import { delimiter, join } from 'node:path';
import { expect, Project, test } from '../project';

const greets = (title: string) => `test('${title}', async ({ odd }) => { expect(await odd.greet()).toBe('hello'); });\n`;

const install = (project: Project, script: string) => {
  project.write({ 'bin/everytest-odd': `#!/bin/sh\n${script}\n` });
  chmodSync(project.at('bin/everytest-odd'), 0o755);
  if (process.platform === 'win32' && !existsSync(project.at('bin/everytest-odd.exe'))) startWithShell(project.at('bin/everytest-odd'));
};

/** Windows starts no scripts, so it gets a program that has `sh` run this one. */
function startWithShell(script: string) {
  const code = `using System.Diagnostics; class Start { static int Main() {
    var shell = Process.Start(new ProcessStartInfo("sh", "\\"${script.replaceAll('\\', '/')}\\"") { UseShellExecute = false });
    shell.WaitForExit(); return shell.ExitCode; } }`;
  const build = `Add-Type -OutputType ConsoleApplication -OutputAssembly '${script}.exe' -TypeDefinition '${code}'`;
  writeFileSync(`${script}.ps1`, build);
  execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', `${script}.ps1`]);
}

test.beforeEach(({ project }) => {
  install(project, `exec node '${join(__dirname, 'suites/plugin.mjs')}'`);
  project.env.PATH = `${project.at('bin')}${delimiter}${process.env.PATH}`;
});

for (const [action, reason] of [
  ['die', 'odd.die(): the odd plugin failed: it stopped with exit code 3'],
  ['hang', 'Test timeout of 1000ms exceeded.\n\n    What happened:\n      … odd.hang() still going'],
  ['babble', 'odd.babble(): the odd plugin failed: it sent something unreadable: '],
  ['answerSomebodyElse', 'Test timeout of 1000ms exceeded.\n\n    What happened:\n      … odd.answerSomebodyElse() still going'],
  ['refuse', 'odd.refuse(): there is no such row'],
  ['fly', 'TypeError: odd.fly is not a function. There is: greet, die, hang, babble, answerSomebodyElse, refuse'],
]) {
  test(`a plugin that has to ${action}`, async ({ project }) => {
    const breaks = `test('breaks', async ({ odd }) => { test.setTimeout(1000); await odd.${action}(); });\n`;
    project.write({ 'a.spec.ts': `import { test, expect } from 'everytest';\n${greets('before')}${breaks}${greets('after')}` });
    const { stdout, exitCode } = await project.check('-j1');
    expect(stdout).toContain(`✗ a.spec.ts:3 › breaks\n\n    ${reason}`);
    expect(stdout).toMatch(/✓ a\.spec\.ts:2 › before[^]*✓ a\.spec\.ts:4 › after/);
    expect(stdout).toContain('1 failed, 2 passed');
    expect(exitCode).toBe(1);
  });
}

test.describe('a plugin that does not start', () => {
  test.beforeEach(({ project }) => project.write({ 'a.spec.ts': `import { test, expect } from 'everytest';\n${greets('greets')}` }));

  test('as it is not there', async ({ project }) => {
    project.env.PATH = process.env.PATH!;
    expect((await project.check()).stdout).toContain('unknown fixture "odd", and there is no plugin everytest-odd');
  });

  test('as it ends at once', async ({ project }) => {
    install(project, 'echo "no licence" >&2; exit 7');
    const { stdout, stderr, exitCode } = await project.check();
    expect(stderr).toContain('no licence');
    expect(stdout).toContain('starting the odd plugin: the odd plugin failed: it stopped with exit code 7');
    expect(exitCode).toBe(1);
  });

  test('as it is killed', async ({ project }) => {
    test.skip(process.platform === 'win32', 'Windows has no signals');
    install(project, 'kill -9 $$');
    expect((await project.check()).stdout).toContain('the odd plugin failed: it was stopped by signal 9');
  });

  test('as it says nothing', async ({ project }) => {
    project.env.PLUGIN_IS = 'silent';
    const { stdout, exitCode } = await project.check('--timeout=1000');
    expect(stdout).toContain('Test timeout of 1000ms exceeded while setting up "odd".');
    expect(exitCode).toBe(1);
  });

  test('as it speaks an older protocol than any', async ({ project }) => {
    project.env.PLUGIN_IS = 'ancient';
    const { stdout, exitCode } = await project.check();
    expect(stdout).toContain('it speaks version 0 of the protocol, and this EveryTest needs 1 or later. Update the plugin');
    expect(exitCode).toBe(1);
  });

  test('as it speaks a newer protocol', async ({ project }) => {
    project.env.PLUGIN_IS = 'newer';
    const { stdout, exitCode } = await project.check();
    expect(stdout).toContain('starting the odd plugin: it speaks version 99 of the protocol, and this EveryTest speaks 1. Update EveryTest');
    expect(exitCode).toBe(1);
  });
});

test('what a plugin has that this EveryTest does not know changes nothing', async ({ project }) => {
  project.env.PLUGIN_IS = 'ahead';
  project.write({
    'a.spec.ts': `import { expect, test } from 'everytest';\n${greets('works')}
test('says what a new code is about', async ({ odd }) => { await odd.wait(); });
test('has no method for a new kind of action', async ({ odd }) => { await odd.stream(); });\n${greets('works after them')}`,
  });
  const { stdout } = await project.check();
  expect(stdout).toContain('2 failed, 2 passed');
  expect(stdout).toContain('odd.wait(): come back later');
  expect(stdout).toContain('TypeError: odd.stream is not a function.');
});
