import { test } from 'everytest';
test('time', async ({ request }) => { console.log('ONE', process.env.WAY, await (await request.get('/time')).text()); });
