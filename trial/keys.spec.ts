import fs from 'node:fs';
import { test as base, expect } from 'everytest';

const HERE = process.env.KEYS_OUT!;
const test = base.extend<{ log: string }>({
  log: async ({}, use, info) => {
    await use(`${HERE}/app-${info.workerIndex}-${info.repeatEachIndex}.log`);
  },
  desktopOptions: async ({ desktopOptions, log }, use) => {
    await use({ ...desktopOptions, env: { ORDER_LOG: log } });
  },
});

test('writes into a field that WPF draws', async ({ desktop, log }) => {
  const field = desktop.getByRole('textbox', { name: 'Customer' });
  const times: number[] = [Date.now()];
  await field.fill('Ada');
  times.push(Date.now());
  await field.press('End');
  times.push(Date.now());
  await desktop.type(' B');
  times.push(Date.now());
  const began = Date.now();
  const isThere = await expect(field).toHaveValue('Ada B', { timeout: 30_000 }).then(() => true, () => false);
  const steps = times.slice(1).map((time, step) => time - times[step]).join(' ');
  const took = Date.now() - began;
  const verdict = isThere ? (took > 1000 ? 'LATE' : 'GOOD') : 'LOST';
  console.log(`KEYS ${verdict} fill/press/type ${steps} then ${took} at ${began}`);
  if (verdict !== 'GOOD') {
    await new Promise((done) => setTimeout(done, 300));
    console.log(fs.readFileSync(log, 'utf8').split('\n').filter(Boolean).map((line) => `  APP ${line}`).join('\n'));
  }
  expect(isThere).toBe(true);
});
