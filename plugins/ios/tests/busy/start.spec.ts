// After a boot iOS starts apps of its own first, in the background. A busy Mac gives them no time, and ours waits behind.
import { spawn, type ChildProcess } from 'node:child_process';
import { test, expect } from 'everytest';

let others: ChildProcess[] = [];

// Before the simulator boots, unlike in busy.spec.ts.
test.beforeAll(() => {
  others = Array.from({ length: 8 }, () => spawn('yes', { stdio: 'ignore' }));
});
test.afterAll(() => others.forEach((other) => other.kill()));

test('the first app starts on a Mac that is busy while it boots', async ({ ios }) => {
  await expect(ios.getByPlaceholder('What to buy')).toBeVisible();
});
