// A shop whose every page asks the database. WAY says which one: passed through EveryTest, or reached over Docker's network.
import { createServer } from 'node:http';
import pg from 'pg';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
let place = process.env.WAY === 'passed' ? process.env.PASSED : process.env.DIRECT;
if (process.env.WAY === 'hop') {
  // One small program between, as an agent in the container would be.
  const hop = spawn('node', ['-e', `require('net').createServer((a) => { a.setNoDelay(); const b = require('net').connect(5432, '${new URL(place).hostname}').setNoDelay(); a.pipe(b).pipe(a); a.on('error', () => {}); b.on('error', () => {}); }).listen(7003, '127.0.0.1', () => console.log('up'))`], { stdio: ['ignore', 'pipe', 'inherit'] });
  await once(hop.stdout, 'data');
  place = place.replace(/@[^/]*/, '@127.0.0.1:7003');
}
const pool = new pg.Pool({ connectionString: place, max: 5 });
await pool.query('create table if not exists goods (id serial primary key, name text, price int)');
await pool.query('create table if not exists carts (who text, good int)');
await pool.query('truncate goods, carts');
await pool.query("insert into goods (name, price) select 'good ' || n, n from generate_series(1, 200) n");
const one = async (text, values) => (await pool.query(text, values)).rows;
createServer(async (request, response) => {
  const url = new URL(request.url, 'http://x');
  const who = url.searchParams.get('who') ?? '';
  if (url.pathname === '/ready') return response.end('yes');
  if (url.pathname === '/time') {
    const times = [];
    for (let count = 0; count < 2000; count++) {
      const began = performance.now();
      await pool.query('select 1');
      times.push(performance.now() - began);
    }
    times.sort((a, b) => a - b);
    return response.end(JSON.stringify({ middle: times[1000], p95: times[1900] }));
  }
  if (url.pathname === '/add') {
    await one('select * from goods where id = $1', [url.searchParams.get('good')]);
    await one('insert into carts values ($1, $2)', [who, url.searchParams.get('good')]);
    await one('select count(*) from carts where who = $1', [who]);
    return response.writeHead(303, { location: `/?who=${who}` }).end();
  }
  // Seven questions, one after the other, as most apps ask them.
  const goods = await one('select * from goods order by id limit 20');
  const [{ count }] = await one('select count(*) from goods');
  const cart = await one('select g.* from carts c join goods g on g.id = c.good where who = $1', [who]);
  for (const id of [1, 2, 3, 4]) await one('select * from goods where id = $1', [id]);
  response.setHeader('content-type', 'text/html');
  response.end(`<h1>${count} goods</h1><p role="status">${cart.length} in the cart</p><ul>${goods.map(({ id, name }) => `<li>${name} <a href="/add?who=${who}&good=${id}">Add ${name}</a></li>`).join('')}</ul>`);
}).listen(process.env.PORT, '127.0.0.1');
