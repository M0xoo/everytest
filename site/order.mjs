// The order on the front page: every step of examples/order/order.spec.ts, beside what it saw. selftest/site/order.spec.ts runs it.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const SEEN = [
  ['Click', '<div class="seen shop"><strong>2 enamel mugs, $36.00</strong><i>Place order</i></div>'],
  ['The page', '<div class="seen"><strong>Order placed</strong><small>It arrives on Thursday.</small></div>'],
  ['The database', '<div class="seen"><table><tr><th>id</th><th>customer</th><th>total</th></tr><tr><td>1042</td><td>Ada</td><td>36</td></tr></table></div>'],
  ['The queue', '<div class="seen"><code>{"id":1042,"state":"placed"}</code></div>'],
  ['The mail', '<div class="seen"><strong>Your order 1042</strong><small>To ada@example.com</small></div>'],
];

export function order(lines, github) {
  const spec = readFileSync(join(import.meta.dirname, '../examples/order/order.spec.ts'), 'utf8');
  const steps = spec.split('\n').filter((line) => line.startsWith('  await ') && !line.includes('.goto(')).map((line) => line.trim());
  if (steps.length !== SEEN.length) throw new Error(`the order has ${steps.length} steps, and the front page shows ${SEEN.length}`);
  const rows = SEEN.map(([name, seen], at) => `<li><div><h2>${name}</h2><pre>${lines(steps[at], 'ts')}</pre></div>${seen}</li>`);
  return `<div class="wrap"><ol class="order">${rows.join('\n')}</ol><p class="fine"><a href="${github}/tree/main/examples/order">The whole test, and the small shop it runs on</a></p></div>`;
}
