import { test, expect } from 'everytest';

test('begins with what the schema puts there', async ({ database }) => {
  await expect(database.table('customers')).toHaveRows([{ name: 'Ada', vip: true }, { name: 'Bob', vip: false }]);
  await expect(database.table('orders')).toBeEmpty();
});

test('adds rows and asks about them', async ({ database }) => {
  await database.insert('orders', [
    { customer: 1, total: 12.5, about: { gift: true, notes: ['ring twice'] } },
    { customer: 1, total: 7.5, due: '2030-01-02T03:04:05Z' },
    { customer: 2, total: 3, state: 'sent' },
  ]);
  await expect(database.table('orders')).toHaveCount(3);
  await expect(database.table('orders', { customer: 1, state: 'placed' })).toHaveCount(2);
  await expect(database.table('orders', { due: null })).toHaveCount(2);
  await expect(database.table('orders')).toContainRow({ about: { gift: true, notes: ['ring twice'] } });
  await expect(database.table('orders')).toContainRow({ due: /^2030-01-02T/ });
  await expect(database.query('SELECT sum(total) FROM orders WHERE customer = $1', 1)).toHaveValue(20);
  expect(await database.query('SELECT id FROM orders WHERE id = ANY ($1) ORDER BY id DESC', [1, 3]).rows()).toEqual([{ id: 3 }, { id: 1 }]);
});

test('changes and deletes', async ({ database }) => {
  await database.insert('orders', { customer: 2, total: 5 });
  expect(await database.run('UPDATE customers SET vip = $1, tags = $2 WHERE name = $3', true, ['new', 'a "b"'], 'Bob')).toBe(1);
  expect(await database.table('customers', { name: 'Bob' }).row()).toEqual({ id: 2, name: 'Bob', vip: true, tags: ['new', 'a "b"'] });
  await database.run('DELETE FROM customers WHERE id = 2');
  await expect(database.table('orders')).toBeEmpty();
});

test('keeps the rules of the schema', async ({ database }) => {
  await expect(database.insert('customers', { name: 'Ada' })).rejects.toThrow('Key (name)=(Ada) already exists.');
  await expect(database.insert('orders', { customer: 1, total: -1 })).rejects.toThrow('violates check constraint');
  await expect(database.insert('orders', { customer: 9, total: 1 })).rejects.toThrow('violates foreign key constraint');
});

test('waits for what a program writes', async ({ database, terminal }) => {
  const env = { DATABASE_URL: await database.address() };
  await terminal.run(`sleep 0.3; psql "$DATABASE_URL" -c "INSERT INTO customers (name) VALUES ('Cleo')"`, { env });
  await expect(database.table('customers')).toContainRow({ name: 'Cleo' });
  await expect(terminal).toHaveExitCode(0);
});
