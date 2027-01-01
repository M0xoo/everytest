// Each of these fails, so that EveryTest shows what is there.
import { expect, test } from 'everytest';

const soon = { timeout: 1000 };

test('database', async ({ database }) => {
  await expect(database.table('orders')).toContainRow({ customer: 'Ada', total: 35 }, soon);
});

test('redis', async ({ redis }) => {
  await redis.set('cart:ada', { mug: 2, tray: 1 });
  await expect(redis.key('cart:ada')).toHaveValue({ mug: 2 }, soon);
});

test('mongodb', async ({ mongodb }) => {
  await mongodb.insert('orders', [{ customer: 'Bob', items: ['tray'] }, { customer: 'Ada', items: ['mug', 'mug'] }]);
  await expect(mongodb.find('orders')).toContainDocument({ customer: 'Ada', items: ['mug'] }, soon);
});

test('rabbitmq', async ({ rabbitmq }) => {
  await rabbitmq.declare('mails');
  await rabbitmq.publish('mails', { to: 'ada@example.com', about: 'order 1042' });
  await expect(rabbitmq.published('mails')).toHaveCount(2, soon);
});

test('kafka', async ({ kafka }) => {
  await kafka.send('orders', { id: 1042, state: 'placed' }, { key: 'ada' });
  await kafka.send('orders', { id: 1042, state: 'paid' }, { key: 'ada' });
  await expect(kafka.topic('orders', 'ada')).toContainMessage({ state: 'sent' }, soon);
});

test('mail', async ({ mail, terminal }) => {
  const env = { MAIL: await mail.address() };
  await terminal.run(`printf 'Subject: Order 1042 is on its way\\n\\nIt arrives on Thursday.\\n' | curl -s "$MAIL" --mail-from shop@example.com --mail-rcpt ada@example.com --upload-file -`, { env });
  await expect(mail.to('ada@example.com')).toContainMessage({ subject: 'Order 1042 was placed' }, soon);
});

test('s3', async ({ s3 }) => {
  await s3.put('bills/1042.json', { customer: 'Ada', total: 36 });
  await expect(s3.object('bills/1042.json')).toHaveValue({ customer: 'Ada', total: 35 }, soon);
});
