import { expect } from 'everytest';
import { test } from './home';

test('npx everytest check, with nothing installed', async ({ home }) => {
  const { stdout, exitCode } = await home.run('npx --yes everytest check');
  expect(stdout).toContain('1 passed');
  expect(exitCode).toBe(0);
});

for (const [manager, add, run, version] of [
  ['npm', 'npm install --save-dev everytest', 'npx everytest check', 'npm --version'],
  ['pnpm', 'echo "registry=$npm_config_registry" >.npmrc; pnpm add -D everytest', 'pnpm exec everytest check', 'pnpm --version'],
  ['yarn', 'touch yarn.lock; yarn add -D everytest', 'yarn everytest check', 'yarn --version'],
  ['bun', 'bun add -d everytest', 'bun x everytest check', 'bun --version'],
] as const) {
  test(`${manager} installs it for a project`, async ({ home }) => {
    test.skip((await home.run(version)).exitCode !== 0, `${manager} is not on this computer`);
    const yarn = { YARN_NPM_REGISTRY_SERVER: home.server, YARN_UNSAFE_HTTP_WHITELIST: 'localhost', YARN_ENABLE_TELEMETRY: '0' };
    const added = await home.run(add, yarn);
    expect(added.exitCode, added.stdout + added.stderr).toBe(0);
    const { stdout, exitCode } = await home.run(run, yarn);
    expect(stdout).toContain('1 passed');
    expect(exitCode).toBe(0);
  });
}

test('starts leave the store of pnpm as it is', async ({ home }) => {
  test.skip((await home.run('pnpm --version')).exitCode !== 0, 'pnpm is not on this computer');
  const added = await home.run('echo "registry=$npm_config_registry" >.npmrc; pnpm add -D everytest');
  expect(added.exitCode, added.stdout + added.stderr).toBe(0);
  const store = `find "$(pnpm store path)" -path '*/files/*' -type f -exec cksum {} + | sort`;
  const before = (await home.run(store)).stdout;
  expect(before).not.toBe('');
  for (let start = 0; start < 2; start++) expect((await home.run('node_modules/.bin/everytest --version')).stdout).toMatch(/^everytest \d/);
  expect((await home.run(store)).stdout).toBe(before);
});
