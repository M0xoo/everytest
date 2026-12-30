CREATE TABLE customers (id serial PRIMARY KEY, name text NOT NULL UNIQUE);
CREATE TABLE orders (id serial PRIMARY KEY, customer integer NOT NULL REFERENCES customers, total integer NOT NULL);
INSERT INTO customers (name) VALUES ('Ada'), ('Bob');
