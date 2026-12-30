import { test, expect } from 'everytest';

test('begins empty', async ({ mongodb }) => {
  await expect(mongodb.find('orders')).toBeEmpty();
});

test('adds documents and asks about them', async ({ mongodb }) => {
  await mongodb.insert('orders', [
    { customer: 'Ada', total: 12.5, about: { gift: true, notes: ['ring twice'] } },
    { customer: 'Ada', total: 7.5, due: { $date: '2030-01-02T03:04:05Z' } },
    { customer: 'Bob', total: 3 },
  ]);
  await expect(mongodb.find('orders')).toHaveCount(3);
  await expect(mongodb.find('orders', { customer: 'Ada' })).toHaveDocuments([{ total: 12.5 }, { total: 7.5 }]);
  await expect(mongodb.find('orders', { total: { $lt: 5 } })).toContainDocument({ customer: /^B/ });
  await expect(mongodb.find('orders')).toContainDocument({ due: '2030-01-02T03:04:05Z' });
  await expect(mongodb.find('orders')).toContainDocument({ about: { gift: true, notes: ['ring twice'] } });
  expect(await mongodb.find('orders', { customer: 'Bob' }).document()).toMatchObject({ customer: 'Bob', total: 3 });
});

test('runs any command', async ({ mongodb }) => {
  await mongodb.run({ createIndexes: 'customers', indexes: [{ key: { name: 1 }, name: 'name', unique: true }] });
  await mongodb.insert('customers', { _id: 1, name: 'Ada' });
  await expect(mongodb.insert('customers', { _id: 2, name: 'Ada' })).rejects.toThrow('duplicate key');
  const answer = await mongodb.run({ update: 'customers', updates: [{ q: { _id: 1 }, u: { $set: { vip: true } } }] });
  expect(answer.nModified).toBe(1);
  await expect(mongodb.find('customers')).toHaveDocuments([{ _id: 1, name: 'Ada', vip: true }]);
});

test('waits for what a program writes', async ({ mongodb, terminal }) => {
  const env = { URL: await mongodb.address() };
  await terminal.run(`${process.env.MONGOSH ?? 'mongosh'} "$URL" --quiet --eval "db.orders.insertOne({ customer: 'Cleo' })"`, { env });
  await expect(mongodb.find('orders')).toContainDocument({ customer: 'Cleo' });
  await expect(terminal).toHaveExitCode(0);
});
