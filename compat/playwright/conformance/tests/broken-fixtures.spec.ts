import { test as base } from '@playwright/test';

const test = base.extend<{ throws: number; forgets: number }, { breaks: number }>({
  throws: async ({}, use) => {
    const double = (number: number) => number * 2;
    if (double(1) === 2) throw new Error('cannot start');
    await use(1);
  },
  forgets: async ({}, use) => {
    const later = () => use(1);
    if (!later) await use(1);
  },
  breaks: [
    async ({}, use) => {
      const double = (number: number) => number * 2;
      if (double(1) === 2) throw new Error('cannot start');
      await use(1);
    },
    { scope: 'worker' },
  ],
});

// A test that takes until its timeout would not count as one that fails.
test.fail('fails at once with a fixture that throws', ({ throws }) => {});
test.fail('fails at once with a fixture that never calls use', ({ forgets }) => {});
test.fail('fails at once with a worker fixture that throws', ({ breaks }) => {});
