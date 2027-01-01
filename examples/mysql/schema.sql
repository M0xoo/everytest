CREATE TABLE customers (
  id int AUTO_INCREMENT PRIMARY KEY,
  name varchar(100) NOT NULL UNIQUE,
  vip boolean NOT NULL DEFAULT false
);
CREATE TABLE orders (
  id int AUTO_INCREMENT PRIMARY KEY,
  customer int NOT NULL,
  total decimal(8, 2) CHECK (total > 0),
  state enum('placed', 'sent') NOT NULL DEFAULT 'placed',
  about json,
  due datetime,
  FOREIGN KEY (customer) REFERENCES customers (id) ON DELETE CASCADE
);
CREATE TRIGGER new_customer AFTER INSERT ON customers FOR EACH ROW
BEGIN
  IF NEW.vip THEN INSERT INTO orders (customer, about) VALUES (NEW.id, '{"gift": true}'); END IF;
END;
INSERT INTO customers (name, vip) VALUES ('Ada', true), ('Bob', false);
DELETE FROM orders;
ALTER TABLE orders AUTO_INCREMENT = 1;
