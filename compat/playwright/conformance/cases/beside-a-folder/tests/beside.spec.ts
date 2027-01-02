import { jobs } from '@acme/lib/jobs/client';
import { expect, test } from '@playwright/test';

test('a file goes before a folder of the same name', () => {
  expect(jobs.name).toBe('jobs');
});
