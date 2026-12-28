import { expect, test } from '@playwright/test';

test('tells about the process', () => {
  expect(process.pid).toBeGreaterThan(1);
  expect(process.ppid).toBeGreaterThan(0);
  expect(['arm64', 'x64']).toContain(process.arch);
  expect(process.version).toMatch(/^v\d+\.\d+\.\d+$/);
  expect(`v${process.versions.node}`).toBe(process.version);
  expect(process.cwd()).toBe(__dirname);
  expect(process.argv.length).toBeGreaterThan(1);
  expect(process.exitCode).toBeUndefined();
});

test('measures time', async () => {
  const [before, exact] = [process.hrtime(), process.hrtime.bigint()];
  const uptime = process.uptime();
  await new Promise((resolve) => setTimeout(resolve, 60));
  const [seconds, rest] = process.hrtime(before);
  expect(seconds * 1e9 + rest).toBeGreaterThan(5e7);
  expect(Number(process.hrtime.bigint() - exact)).toBeGreaterThan(5e7);
  expect(process.uptime() - uptime).toBeGreaterThan(0.05);
});

test('prints without a new line', () => {
  expect(process.stdout.write('one ')).toBe(true);
  expect(process.stderr.write('two\n')).toBe(true);
});

test('calls what is next', async () => {
  const order: string[] = [];
  await new Promise<void>((resolve) => {
    process.nextTick((name: string) => { order.push(name); resolve(); }, 'later');
    order.push('now');
  });
  expect(order).toEqual(['now', 'later']);
});
