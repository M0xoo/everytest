CREATE TYPE state AS ENUM ('placed', 'sent');
CREATE TABLE customers (
  id serial PRIMARY KEY,
  name text NOT NULL UNIQUE,
  vip boolean NOT NULL DEFAULT false,
  tags text[] NOT NULL DEFAULT '{}'
);
CREATE TABLE orders (
  id serial PRIMARY KEY,
  customer integer NOT NULL REFERENCES customers ON DELETE CASCADE,
  total numeric(8, 2) CHECK (total > 0),
  state state NOT NULL DEFAULT 'placed',
  about jsonb,
  due timestamptz
);
INSERT INTO customers (name, vip) VALUES ('Ada', true), ('Bob', false);
