// Waiting for a phone is not the test's time. The start of the app on it is.
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { join } from 'node:path';
import { expect, test } from '../project';

test('an app that never starts takes no longer than the test may', async ({ project }) => {
  const phone = spawn('node', [join(__dirname, 'suites/silent-phone.mjs')]);
  try {
    const [port] = await once(phone.stdout, 'data');
    project.env.ANDROID_ADB_SERVER_PORT = String(port).trim();
    project.write({
      'a.spec.ts': `import { test } from 'everytest';
test.use({ androidOptions: { serial: 'emulator-5600-stand-in', package: 'org.example.shop' } });
test('never starts', async ({ android }) => {});
test('starts', async ({ android }) => {});
`,
    });
    const began = Date.now();
    const { stdout, exitCode } = await project.check('-j1', '--timeout=3000');
    expect(stdout).toContain('setting up the "android" fixture: the app org.example.shop did not start within 3000 ms, the time the test has');
    expect(stdout).toContain('1 failed, 1 passed');
    expect(exitCode).toBe(1);
    expect(Date.now() - began).toBeLessThan(60_000);
  } finally {
    phone.kill();
  }
});

test('an app whose process Android took away is started again', async ({ project }) => {
  const phone = spawn('node', [join(__dirname, 'suites/silent-phone.mjs'), 'killed']);
  try {
    const [port] = await once(phone.stdout, 'data');
    project.env.ANDROID_ADB_SERVER_PORT = String(port).trim();
    project.write({
      'a.spec.ts': `import { test } from 'everytest';
test.use({ androidOptions: { serial: 'emulator-5600-stand-in', package: 'org.example.shop' } });
test('starts', async ({ android }) => {});
`,
    });
    const { stdout, exitCode } = await project.check('-j1', '--timeout=20000');
    expect(stdout).toContain('1 passed');
    expect(exitCode).toBe(0);
  } finally {
    phone.kill();
  }
});
