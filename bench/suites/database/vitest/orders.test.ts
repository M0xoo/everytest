import { randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { afterEach, beforeEach, expect, test } from 'vitest';

const schema = readFileSync('schema.sql', 'utf8');
let database: DatabaseSync;

beforeEach(() => {
  database = new DatabaseSync(process.env.EFFECTS ? `${process.env.EFFECTS}/${randomUUID()}.db` : ':memory:');
  database.exec(schema);
});
afterEach(() => database.close());

const all = (statement: string, ...values: (string | number)[]) => database.prepare(statement).all(...values);
const run = (statement: string, ...values: (string | number)[]) => database.prepare(statement).run(...values);

test('begins with what the schema puts there', () => {
  expect(all('SELECT name, vip FROM customers')).toEqual([{ name: 'Ada', vip: 1 }, { name: 'Bob', vip: 0 }]);
  expect(all('SELECT * FROM orders')).toEqual([]);
});

test('adds an order', () => {
  run('INSERT INTO orders (customer, total, note) VALUES (?, ?, ?)', 1, 12.5, 'gift');
  expect(all('SELECT customer, total, note FROM orders')).toEqual([{ customer: 1, total: 12.5, note: 'gift' }]);
});

test('adds up what a customer spent', () => {
  const insert = database.prepare('INSERT INTO orders (customer, total) VALUES (?, ?)');
  for (const [customer, total] of [[1, 12.5], [1, 7.5], [2, 3]]) insert.run(customer, total);
  expect(all('SELECT total FROM spent WHERE name = ?', 'Ada')[0].total).toBe(20);
});

test('changes a customer', () => {
  expect(run('UPDATE customers SET vip = 1 WHERE name = ?', 'Bob').changes).toBe(1);
  expect(all('SELECT * FROM customers WHERE name = ?', 'Bob')).toEqual([{ id: 2, name: 'Bob', vip: 1 }]);
});

test('deletes the orders with their customer', () => {
  run('INSERT INTO orders (customer, total) VALUES (2, 5)');
  run('DELETE FROM customers WHERE id = 2');
  expect(all('SELECT * FROM orders')).toEqual([]);
});

test('refuses a second customer with the same name', () => {
  expect(() => run("INSERT INTO customers (name) VALUES ('Ada')")).toThrow('UNIQUE constraint failed: customers.name');
});

test('refuses an order for nobody', () => {
  expect(() => run('INSERT INTO orders (customer, total) VALUES (9, 1)')).toThrow('FOREIGN KEY constraint failed');
});

test('refuses an order for nothing', () => {
  expect(() => run('INSERT INTO orders (customer, total) VALUES (1, -1)')).toThrow('CHECK constraint failed');
});
