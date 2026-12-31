// A small shop: an order goes into the database, then to the queue, then to the customer by mail.
import { createServer } from 'node:http';
import { Kafka, logLevel } from 'kafkajs';
import { createTransport } from 'nodemailer';
import pg from 'pg';

const database = new pg.Pool({ connectionString: process.env.DATABASE_URL });
const queue = new Kafka({ brokers: [process.env.KAFKA], logLevel: logLevel.ERROR }).producer();
const mail = createTransport(process.env.MAIL);
await queue.connect();

const page = (body) => `<!doctype html><html lang="en"><meta charset="utf-8"><title>Tinmug</title><main>${body}</main></html>`;
const CART = page('<h1>Your cart</h1><p>2 enamel mugs, $36.00</p><form method="post" action="/orders"><button>Place order</button></form>');

async function order() {
  const { rows } = await database.query("INSERT INTO orders (customer, total) VALUES ('Ada', 36) RETURNING id");
  const [{ id }] = rows;
  await queue.send({ topic: 'orders', messages: [{ value: JSON.stringify({ id, state: 'placed' }) }] });
  await mail.sendMail({ from: 'shop@example.com', to: 'ada@example.com', subject: `Your order ${id}`, text: 'It arrives on Thursday.' });
}

const server = createServer(async (request, response) => {
  if (request.method === 'POST') await order();
  response.setHeader('content-type', 'text/html');
  response.end(request.method === 'POST' ? page('<h1>Order placed</h1><p>It arrives on Thursday.</p>') : CART);
});
server.listen(0, '127.0.0.1', () => console.log(`http://127.0.0.1:${server.address().port}`));
