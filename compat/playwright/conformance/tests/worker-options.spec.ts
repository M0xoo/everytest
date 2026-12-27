import { test as base, expect } from '@playwright/test';

const test = base.extend<{}, { region: string; client: { region: string; id: number } }>({
  region: ['eu', { option: true, scope: 'worker' }],
  client: [async ({ region }, use) => use({ region, id: Math.random() }), { scope: 'worker' }],
});
test.use({ region: 'us' });
let first: number;

test('builds worker fixtures from worker options', ({ client }) => {
  first = client.id;
  expect(client.region).toBe('us');
});
test('shares them between tests', ({ client }) => expect(client.id).toBe(first));
