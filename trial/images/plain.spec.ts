import { test, expect } from 'everytest'; test('plain', async ({ request }) => { expect(await (await request.get(process.env.APP)).text()).toBe('hello'); });
