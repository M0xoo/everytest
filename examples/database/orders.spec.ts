import { test, expect } from 'everytest';

test('begins with what the schema puts there', async ({ database }) => {
  await expect(database.table('customers')).toHaveRows([{ name: 'Ada', vip: true }, { name: 'Bob', vip: false }]);
  await expect(database.table('orders')).toBeEmpty();
});

test('adds rows and asks about them', async ({ database }) => {
  await database.insert('orders', [
    { customer: 1, total: 12.5, note: 'gift' },
    { customer: 1, total: 7.5 },
    { customer: 2, total: 3 },
  ]);
  await expect(database.table('orders')).toHaveCount(3);
  await expect(database.table('orders', { customer: 1 })).toHaveCount(2);
  await expect(database.table('orders', { note: null })).toHaveCount(2);
  await expect(database.table('orders')).toContainRow({ note: /^gi/ });
  await expect(database.table('orders')).not.toContainRow({ total: 99 });
  await expect(database.query('SELECT total FROM spent WHERE name = ?', 'Ada')).toHaveValue(20);
  expect(await database.query('SELECT name, total FROM spent ORDER BY total').rows()).toEqual([
    { name: 'Bob', total: 3 },
    { name: 'Ada', total: 20 },
  ]);
  expect(await database.query('SELECT count(*) FROM orders').value()).toBe(3);
});

test('changes and deletes', async ({ database }) => {
  await database.insert('orders', { customer: 2, total: 5 });
  expect(await database.run('UPDATE customers SET vip = 1 WHERE name = ?', 'Bob')).toBe(1);
  expect(await database.table('customers', { name: 'Bob' }).row()).toEqual({ id: 2, name: 'Bob', vip: 1 });
  await database.run('DELETE FROM customers WHERE id = 2');
  await expect(database.table('orders')).toBeEmpty();
});

test('keeps the rules of the schema', async ({ database }) => {
  await expect(database.insert('customers', { name: 'Ada' })).rejects.toThrow('UNIQUE constraint failed: customers.name');
  await expect(database.insert('orders', { customer: 1, total: -1 })).rejects.toThrow('CHECK constraint failed');
  await expect(database.insert('orders', { customer: 9, total: 1 })).rejects.toThrow('FOREIGN KEY constraint failed');
});

test.describe('a file', () => {
  test.use({ databaseOptions: { file: 'shop.db', fresh: true, setup: ['schema.sql'] } });

  test('waits for what a program writes', async ({ database, terminal }) => {
    await terminal.run(`sleep 0.3; sqlite3 -cmd '.timeout 2000' shop.db "INSERT INTO customers (name) VALUES ('Cleo')"`);
    await expect(database.table('customers')).toContainRow({ name: 'Cleo' });
    await expect(terminal).toHaveExitCode(0);
  });

  test('is as it was before', async ({ database }) => {
    await expect(database.table('customers')).toHaveCount(2);
  });
});
