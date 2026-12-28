import { test, expect } from 'everytest';

test('begins empty', async ({ storage }) => {
  await expect(storage.objects()).toHaveCount(0);
});

test('writes files and reads them', async ({ storage }) => {
  await storage.put('bills/1.json', { total: 12.5 });
  await storage.put('page.html', '<h1>Shop</h1>', { type: 'text/html' });
  await storage.putFile('letters/ada.txt', 'letter.txt');
  await expect(storage.object('bills/1.json')).toHaveValue({ total: 12.5 });
  await expect(storage.object('letters/ada.txt')).toHaveValue(/Ada/);
  await expect(storage.objects('bills/')).toHaveCount(1);
  expect(await storage.objects().keys()).toEqual(['bills/1.json', 'letters/ada.txt', 'page.html']);
  expect(await storage.object('page.html').about()).toEqual({ size: 13, type: 'text/html' });
});

test('waits for what a program writes', async ({ storage, terminal }) => {
  const { origin, username, password, pathname } = new URL(await storage.address());
  const env = { AWS_ENDPOINT_URL: origin, AWS_ACCESS_KEY_ID: username, AWS_SECRET_ACCESS_KEY: password, AWS_REGION: 'us-east-1' };
  await terminal.run(`sleep 0.3; echo paid | aws s3 cp - s3:/${pathname}/state.txt`, { env });
  await expect(storage.object('state.txt')).toHaveValue('paid\n', { timeout: 20_000 });
  await expect(terminal).toHaveExitCode(0);
});
