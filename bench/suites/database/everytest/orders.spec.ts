import { expect, test as base } from 'everytest';

const test = !process.env.EFFECTS ? base : base.extend({
  databaseOptions: async ({}, use, info) => use({ setup: ['schema.sql'], file: `${process.env.EFFECTS}/${info.testId}.db`, fresh: true }),
});

test('begins with what the schema puts there', async ({ database }) => {
  await expect(database.table('customers')).toHaveRows([{ name: 'Ada', vip: true }, { name: 'Bob', vip: false }]);
  await expect(database.table('orders')).toBeEmpty();
});

test('adds an order', async ({ database }) => {
  await database.insert('orders', { customer: 1, total: 12.5, note: 'gift' });
  await expect(database.table('orders')).toHaveRows([{ customer: 1, total: 12.5, note: 'gift' }]);
});

test('adds up what a customer spent', async ({ database }) => {
  await database.insert('orders', [{ customer: 1, total: 12.5 }, { customer: 1, total: 7.5 }, { customer: 2, total: 3 }]);
  await expect(database.query('SELECT total FROM spent WHERE name = ?', 'Ada')).toHaveValue(20);
});

test('changes a customer', async ({ database }) => {
  expect(await database.run('UPDATE customers SET vip = 1 WHERE name = ?', 'Bob')).toBe(1);
  expect(await database.table('customers', { name: 'Bob' }).row()).toEqual({ id: 2, name: 'Bob', vip: 1 });
});

test('deletes the orders with their customer', async ({ database }) => {
  await database.insert('orders', { customer: 2, total: 5 });
  await database.run('DELETE FROM customers WHERE id = 2');
  await expect(database.table('orders')).toBeEmpty();
});

test('refuses a second customer with the same name', async ({ database }) => {
  await expect(database.insert('customers', { name: 'Ada' })).rejects.toThrow('UNIQUE constraint failed: customers.name');
});

test('refuses an order for nobody', async ({ database }) => {
  await expect(database.insert('orders', { customer: 9, total: 1 })).rejects.toThrow('FOREIGN KEY constraint failed');
});

test('refuses an order for nothing', async ({ database }) => {
  await expect(database.insert('orders', { customer: 1, total: -1 })).rejects.toThrow('CHECK constraint failed');
});
