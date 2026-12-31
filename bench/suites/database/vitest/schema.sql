CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, vip INTEGER NOT NULL DEFAULT 0);
CREATE TABLE orders (
  id INTEGER PRIMARY KEY,
  customer INTEGER NOT NULL REFERENCES customers (id) ON DELETE CASCADE,
  total REAL NOT NULL CHECK (total > 0),
  note TEXT
);
CREATE VIEW spent AS SELECT name, sum(total) AS total FROM customers JOIN orders ON customer = customers.id GROUP BY name;
INSERT INTO customers (name, vip) VALUES ('Ada', 1), ('Bob', 0);
