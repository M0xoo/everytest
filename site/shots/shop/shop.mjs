// The made-up shop in the pictures: its pages, and `node shop.mjs cart` in a terminal.
import { createServer } from 'node:http';

const PRICE = 18, money = (amount) => `$${amount}.00`;

const page = (title, body) => `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>${title} · Tinmug</title><style>
*{box-sizing:border-box;margin:0}body{font:16px/1.5 system-ui,sans-serif;color:#17191d;background:#fff}
header{display:flex;gap:24px;align-items:center;padding:18px 28px;border-bottom:1px solid #e3e6ea}header b{font-size:19px;margin-right:auto}
a{color:inherit;text-decoration:none}main{max-width:720px;margin:0 auto;padding:36px 28px}h1{font-size:30px;letter-spacing:-.02em;margin-bottom:22px}
.row{display:flex;align-items:center;gap:18px;background:#f3f5f8;border-radius:14px;padding:18px;margin-bottom:14px}.row p{margin-right:auto}.row small{display:block;color:#5b636e;font-size:14px}
.mug{width:64px;height:64px;border-radius:12px;background:#e5e9f0;display:grid;place-items:center;flex:none}
button{font:600 16px system-ui,sans-serif;border:0;border-radius:10px;padding:12px 20px;background:#17191d;color:#fff}.row button{background:#dfe4eb;color:#17191d;padding:6px 13px}
dl{display:grid;grid-template-columns:1fr auto;gap:8px;margin:22px 4px 26px}dd{text-align:right}.sum{font-weight:650;font-size:18px}
input{font:16px system-ui,sans-serif;width:100%;padding:12px 14px;border:1px solid #c9cfd8;border-radius:10px;margin-bottom:20px}
.ok{display:flex;gap:14px;align-items:center;margin-bottom:8px}.ok h1{margin:0}.ok svg{flex:none}
</style><header><a href="/"><b>Tinmug</b></a><a href="/">Shop</a><a href="/cart">Cart</a></header><main>${body}</main></html>`;

const mug = (color) => `<span class="mug"><svg width="36" height="36" viewBox="0 0 36 36"><rect x="5" y="8" width="20" height="21" rx="4" fill="${color}"/><path d="M25 13h2a5 5 0 0 1 0 10h-2" fill="none" stroke="${color}" stroke-width="3.5"/><rect x="5" y="8" width="20" height="3" fill="#17191d"/></svg></span>`;
const MUGS = [['Enamel mug', 'Red', '#d2503a'], ['Camping mug', 'Green', '#2f7d5b'], ['Tall mug', 'Blue', '#3a66b8']];

const PAGES = {
  '/': page('Shop', `<h1>Mugs</h1><input aria-label="Search" placeholder="Search">${MUGS.map(([name, color, paint]) => `<div class="row">${mug(paint)}<p>${name}<small>${color}</small></p>${money(PRICE)}</div>`).join('')}
<script>document.querySelector('input').oninput = ({ target }) => { for (const row of document.querySelectorAll('.row')) row.hidden = !row.textContent.toLowerCase().includes(target.value.toLowerCase()), row.style.display = row.hidden ? 'none' : '' }</script>`),
  '/cart': page('Cart', `<h1>Your cart</h1><div class="row">${mug('#d2503a')}<p>Enamel mug<small>Red</small></p><button aria-label="One less">−</button><b id="count">1</b><button aria-label="One more">+</button></div>
<dl><dt>Delivery</dt><dd>free</dd><dt class="sum">Total</dt><dd class="sum" id="total">${money(PRICE)}</dd></dl><button id="place">${process.env.BUTTON ?? 'Place your order'}</button>
<script>let count = 1; const show = (by) => { count = Math.max(1, count + by); document.querySelector('#count').textContent = count; document.querySelector('#total').textContent = '$' + count * ${PRICE} + '.00' };
document.querySelector('[aria-label="One less"]').onclick = () => show(-1); document.querySelector('[aria-label="One more"]').onclick = () => show(1);
document.querySelector('#place').onclick = async () => { await fetch('/api/orders', { method: 'POST', body: JSON.stringify({ count }) }); location.href = '/order' }</script>`),
  '/order': page('Order 1042', `<div class="ok"><svg width="40" height="40" viewBox="0 0 40 40"><circle cx="20" cy="20" r="20" fill="#11734a"/><path d="m12 21 6 6 11-13" fill="none" stroke="#fff" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/></svg><h1>Order placed</h1></div><p>It arrives on Thursday.</p><br><div class="row">${mug('#d2503a')}<p>Order 1042<small>2 enamel mugs</small></p>${money(2 * PRICE)}</div>`),
};

if (process.argv[2] === 'cart') {
  console.log(`2 enamel mugs      ${money(2 * PRICE)}\nDelivery             free\n\nTotal              ${money(2 * PRICE)}\n\nPlace the order? [y/n]`);
  process.stdin.once('data', () => { console.log('\nOrder placed\nOrder 1042, on Thursday'); process.exit(); });
} else {
  createServer((request, response) => {
    if (request.method === 'POST') return setTimeout(() => response.writeHead(201, { 'content-type': 'application/json' }).end('{"order":1042}'), Number(process.env.ANSWER ?? 120));
    const found = PAGES[request.url];
    response.writeHead(found ? 200 : 404, { 'content-type': 'text/html' }).end(found);
  }).listen(3000, '127.0.0.1');
}
