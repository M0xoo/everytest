import { test, expect } from 'everytest'; test('safe', async ({ request }) => { expect((await request.get('https://nodejs.org/dist/index.json')).status()).toBe(200); });
