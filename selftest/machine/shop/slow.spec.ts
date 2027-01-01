import { test } from 'everytest';

test('takes long', async () => {
  test.setTimeout(300_000);
  await new Promise((done) => setTimeout(done, 200_000));
});
