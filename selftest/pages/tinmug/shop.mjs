// A made-up shop for mugs, for the pictures of the pages. `words.txt` says what the button at the end is called.
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';

const MUGS = { green: ['Enamel mug, green', '#3f7f63'], blue: ['Enamel mug, blue', '#3b6a9c'], red: ['Camping mug, red', '#b8493d'], sand: ['Tall mug, sand', '#c9a66b'], black: ['Small mug, black', '#33383d'], white: ['Soup mug, white', '#dcdfe0'] };
const mug = (color, size = 150) =>
  `<svg viewBox="0 0 120 100" width="${size}" aria-hidden="true"><path d="M84 32h12a14 14 0 0 1 0 40H82" fill="none" stroke="${color}" stroke-width="8"/><path d="M22 18h62v58a12 12 0 0 1-12 12H34a12 12 0 0 1-12-12z" fill="${color}"/><path d="M18 14h70v8H18z" fill="#23302b"/></svg>`;
const card = ([id, [name, color]]) => `<li>${mug(color)}<a href="/mug/${id}">${name}</a><span>$14</span></li>`;

const PAGES = {
  '/': () => `<h1>Mugs for outside</h1><ul>${Object.entries(MUGS).map(card).join('')}</ul>`,
  '/mug': id => `<div class="two">${mug(MUGS[id][1], 340)}<div><h1>${MUGS[id][0]}</h1><p>Steel, with two coats of enamel. Holds 350 ml.</p><p class="price">$14</p><a class="button" role="button" href="/cart">Add to cart</a></div></div>`,
  '/cart': () => `<h1>Your cart</h1><p class="row">${mug(MUGS.green[1], 80)}Enamel mug, green <input aria-label="Quantity" type="number" value="1" oninput="total.value='Total $'+this.value*14"></p><output id="total">Total $14</output><p><a class="button" role="button" href="/checkout">Check out</a></p>`,
  '/checkout': () => `<h1>Check out</h1><form action="/done"><label>Email<input name="email" type="email" required></label><label>Note for the driver<input name="note"></label><p class="row">Enamel mug, green <output>Total $18</output></p><button>${readFileSync('words.txt', 'utf8').trim()}</button></form>`,
  '/done': () => '<h1>Thank you</h1><p>Your order is on its way.</p>',
  '/search': (_, query) => {
    const found = Object.entries(MUGS).filter(([, [name]]) => name.toLowerCase().includes(query.get('q').toLowerCase()));
    return `<h1>${found.length ? `Mugs with “${query.get('q')}”` : 'Nothing found'}</h1><ul>${found.map(card).join('')}</ul>`;
  },
};
const STYLE = `*{box-sizing:border-box}body{margin:0;background:#faf8f3;color:#23302b;font:18px/1.5 system-ui,sans-serif}header{display:flex;gap:32px;align-items:center;padding:20px 56px;border-bottom:1px solid #ddd8cb}header a{color:inherit;text-decoration:none}header b{font-size:22px;margin-right:auto}
main{padding:40px 56px}h1{font-size:44px;margin:0 0 28px}ul{list-style:none;padding:0;display:grid;grid-template-columns:repeat(3,1fr);gap:28px}li{background:#fff;border:1px solid #e4dfd2;border-radius:12px;padding:22px;display:grid;gap:6px}li a{color:inherit;font-weight:600}.two{display:grid;grid-template-columns:380px 1fr;gap:56px}.price{font-size:28px}
.button,button{display:inline-block;background:#2f6b52;color:#fff;border:0;border-radius:8px;padding:14px 26px;font:600 18px system-ui;text-decoration:none}label{display:grid;gap:6px;max-width:520px;margin-bottom:20px}input{font:inherit;padding:11px 14px;border:1px solid #b9b4a6;border-radius:8px}input[type=number]{width:90px}.row{display:flex;gap:20px;align-items:center}output{font-weight:600}`;

createServer((request, response) => {
  const { pathname, searchParams } = new URL(request.url, 'http://localhost');
  const [, first, id] = pathname.split('/');
  const page = PAGES[`/${first}`];
  // As long as a small shop takes, so that the timeline has something to show.
  setTimeout(() => {
    response.writeHead(page ? 200 : 404, { 'content-type': 'text/html; charset=utf-8' });
    response.end(page && `<!doctype html><html lang="en"><title>Tinmug</title><style>${STYLE}</style><header><b>Tinmug</b><form action="/search"><input name="q" aria-label="Search"></form><a href="/cart">Cart</a></header><main>${page(id, searchParams)}</main></html>`);
  }, 120 + ((pathname.length * 37) % 160));
}).listen(Number(process.env.PORT), '127.0.0.1');
