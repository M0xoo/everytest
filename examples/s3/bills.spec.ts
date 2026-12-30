import { test, expect } from 'everytest';

test('begins empty', async ({ s3 }) => {
  await expect(s3.objects()).toHaveCount(0);
});

test('writes files and reads them', async ({ s3 }) => {
  await s3.put('bills/1.json', { total: 12.5 });
  await s3.put('page.html', '<h1>Shop</h1>', { type: 'text/html' });
  await s3.putFile('letters/ada.txt', 'letter.txt');
  await expect(s3.object('bills/1.json')).toHaveValue({ total: 12.5 });
  await expect(s3.object('letters/ada.txt')).toHaveValue(/Ada/);
  await expect(s3.objects('bills/')).toHaveCount(1);
  expect(await s3.objects().keys()).toEqual(['bills/1.json', 'letters/ada.txt', 'page.html']);
  expect(await s3.object('page.html').about()).toEqual({ size: 13, type: 'text/html' });
});

test('waits for what a program writes', async ({ s3, terminal }) => {
  const { origin, username, password, pathname } = new URL(await s3.address());
  const env = { AWS_ENDPOINT_URL: origin, AWS_ACCESS_KEY_ID: username, AWS_SECRET_ACCESS_KEY: password, AWS_REGION: 'us-east-1' };
  await terminal.run(`sleep 0.3; echo paid | aws s3 cp - s3:/${pathname}/state.txt`, { env });
  await expect(s3.object('state.txt')).toHaveValue('paid\n', { timeout: 20_000 });
  await expect(terminal).toHaveExitCode(0);
});
