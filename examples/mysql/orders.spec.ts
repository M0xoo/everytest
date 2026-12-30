import { test, expect } from 'everytest';

test('begins with what the schema puts there', async ({ database }) => {
  await expect(database.table('customers')).toHaveRows([{ name: 'Ada', vip: true }, { name: 'Bob', vip: false }]);
  await expect(database.table('orders')).toBeEmpty();
});

test('adds rows and asks about them', async ({ database }) => {
  await database.insert('orders', [
    { customer: 1, total: 12.5, about: { gift: true, notes: ['ring twice'] } },
    { customer: 1, total: 7.5, due: '2030-01-02 03:04:05' },
    { customer: 2, total: 3, state: 'sent' },
  ]);
  await expect(database.table('orders')).toHaveCount(3);
  await expect(database.table('orders', { customer: 1, state: 'placed' })).toHaveCount(2);
  await expect(database.table('orders', { due: null })).toHaveCount(2);
  await expect(database.table('orders', { about: { notes: ['ring twice'], gift: true } })).toHaveCount(1);
  await expect(database.table('orders')).toContainRow({ about: { gift: true, notes: ['ring twice'] } });
  await expect(database.table('orders', { due: '2030-01-02 03:04:05' })).toContainRow({ due: '2030-01-02 03:04:05' });
  await expect(database.query('SELECT sum(total) FROM orders WHERE customer = ?', 1)).toHaveValue(20);
});

test('changes and deletes', async ({ database }) => {
  await database.insert('customers', { name: 'Cleo', vip: true });
  await expect(database.table('orders')).toHaveRows([{ customer: 3, about: { gift: true } }]);
  expect(await database.run('UPDATE customers SET vip = ? WHERE name = ?', true, 'Bob')).toBe(1);
  expect(await database.table('customers', { name: 'Bob' }).row()).toEqual({ id: 2, name: 'Bob', vip: 1 });
  await database.run('DELETE FROM customers WHERE id = 3');
  await expect(database.table('orders')).toBeEmpty();
});

test('keeps the rules of the schema', async ({ database }) => {
  await expect(database.insert('customers', { name: 'Ada' })).rejects.toThrow("Duplicate entry 'Ada'");
  await expect(database.insert('orders', { customer: 1, total: -1 })).rejects.toThrow(/constraint .* (is violated|failed)/i);
  await expect(database.insert('orders', { customer: 9, total: 1 })).rejects.toThrow('a foreign key constraint fails');
});

test('waits for what a program writes', async ({ database, terminal }) => {
  const url = new URL(await database.address());
  const env = { MYSQL_PWD: url.password };
  const login = `-h ${url.hostname} -P ${url.port} -u ${url.username} ${url.pathname.slice(1)}`;
  await terminal.run(`sleep 0.3; mysql ${login} -e "INSERT INTO customers (name) VALUES ('Dora')"`, { env });
  await expect(database.table('customers')).toContainRow({ name: 'Dora' });
  await expect(terminal).toHaveExitCode(0);
});
