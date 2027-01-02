// Pictures are outside the heap of Node. V8 goes through all of it again for every 64 MB of them, and what the helper
// does about that must not let them pile up. Later versions than Node 24 count them in another way and still collect more often.
import { expect, test } from '../project';

test('many large pictures cost few collections, and little room', async ({ project }) => {
  const { stdout } = await project.run(['node', '--version']);
  test.skip(!stdout.startsWith('v24.'), 'V8 counts in another way there');
  project.env.EVERYTEST_RUNTIME = 'native';
  project.write({
    'playwright.config.ts': 'export default {};',
    'pictures.ts': `import { GCProfiler, getHeapStatistics } from 'node:v8';
import { runInNewContext } from 'node:vm';
const profiler = new GCProfiler();
profiler.start();
const kept: Buffer[] = [];
let most = 0;
export const take = (at: number) => {
  kept[at % 6] = Buffer.alloc(32 << 20);
  most = Math.max(most, getHeapStatistics().external_memory);
};
export const seen = () => {
  const whole = profiler.stop().statistics.filter(({ gcType }) => gcType === 'MarkSweepCompact').length;
  return { isFew: whole < 12, isLittle: most < 1_000_000_000, gc: runInNewContext('typeof gc'), said: whole + ' collections, ' + most + ' bytes' };
};`,
    'a.spec.ts': `import { expect, test } from '@playwright/test';
import { seen, take } from './pictures';
test('takes pictures', () => {
  for (let at = 0; at < 90; at++) take(at);
  const { said, ...rest } = seen();
  console.log(said);
  expect(rest).toEqual({ isFew: true, isLittle: true, gc: 'undefined' });
});`,
  });
  const { said } = await project.check();
  expect(said).toContain('1 passed');
});
