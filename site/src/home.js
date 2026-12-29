import { mount, MODULES } from './scene.js';

const root = document.documentElement.dataset.root;
const $ = q => document.querySelector(q);
const S = s => `<span class="st">${s}</span>`;
const open = f => `test(${S("'places an order'")}, async ({ <span class="fx">${f}</span> }) => {`;
const see = f => `await expect(<span class="fx">${f}</span>.getByText(${S("'Order placed'")})).toBeVisible();`;
const role = `getByRole(${S("'button'")}, { name: ${S("'Place order'")} })`;
const tests = {
  page: [`await <span class="fx">page</span>.goto(${S("'/cart'")});`, `await <span class="fx">page</span>.${role}.click();`, see('page')],
  terminal: [`await <span class="fx">terminal</span>.run(${S("'tinmug cart'")});`, `await <span class="fx">terminal</span>.press(${S("'Enter'")});`, see('terminal')],
  android: [`await <span class="fx">android</span>.launch();`, `await <span class="fx">android</span>.${role}.tap();`, see('android')],
  ios: [`await <span class="fx">ios</span>.launch();`, `await <span class="fx">ios</span>.${role}.tap();`, see('ios')],
  redis: [`await <span class="fx">redis</span>.seed({ ${S("'cart:42'")}: ${S("'2 mugs'")} });`, `await placeOrder(${S("'cart:42'")});`, `await expect(<span class="fx">redis</span>).toHaveKey(${S("'order:1042'")});`],
};
const steps = {}; let current = 'page', scene;
function code() {
  $('#code').innerHTML = [open(current), ...tests[current].map(l => '  ' + l), '});'].map((l, i) => `<span class="cl${steps[current] === i - 1 && i && i < 4 ? ' now' : ''}" style="--i:${l.search(/\S/)}">${l.trim().replace(/\.(?=[a-z])/gi, '<wbr>.')}</span>`).join('');
}
for (const m of MODULES) {
  const b = document.createElement('button'); b.textContent = m.label; b.dataset.id = m.id; b.onclick = () => pick(m.id); $('.bays').append(b);
  $('.runs').insertAdjacentHTML('beforeend', `<li data-id="${m.id}"><i></i><span>${m.label === 'Your plugin' ? 'Your plugin: Redis' : m.label}</span><span></span></li>`);
}
function show(id) {
  current = id; code(); scene?.select(id);
  for (const b of $('.bays').children) b.ariaPressed = b.dataset.id === id;
}
function pick(id) { show(id); scene?.play(id); $(`.bays [data-id=${id}]`).scrollIntoView({ block: 'nearest', inline: 'center' }); }
function onStep(id, step) { steps[id] = step; const li = $(`.runs [data-id=${id}]`); li.dataset.s = step; li.lastChild.textContent = step === 2 ? 'passed' : ''; if (id === current) code(); }
function onLayout(at, narrow) { $('.bays').classList.add('on'); if (narrow) return; const top = $('#stage').offsetTop, left = $('#stage').offsetLeft; for (const p of at) { const b = $(`.bays [data-id=${p.id}]`); b.style.transform = `translate(${left + p.x}px,${top + p.y}px) translate(-50%,-50%)`; } }
const all = () => MODULES.forEach((m, i) => scene?.play(m.id, i * 170));
$('#all').onclick = () => { all(); $('#stage').scrollIntoView({ block: 'center' }); };
const dark = () => document.documentElement.dataset.theme === 'dark';
addEventListener('themechange', () => scene?.theme(dark()));
show('page');
try { scene = await mount($('#stage'), { onStep, onPick: pick, onLayout }); scene.theme(dark()); show('page'); setTimeout(() => MODULES.slice(0, 4).forEach((m, i) => scene.play(m.id, i * 170)), 1700); }
catch (error) { console.error(error); $('#stage').innerHTML = `<img src="${root}poster-${dark() ? 'dark' : 'light'}.jpg" alt="A dock with a web page, a terminal, an Android phone and an iPhone plugged in, and a plugin about to join them">`; $('.bays').classList.add('on', 'flat'); }
function join() {
  const box = $('.join').getBoundingClientRect(); let out = '';
  for (const i of [0, 1, 2]) {
    const a = $(`[data-a="${i}"]`).getBoundingClientRect(), b = $(`[data-b="${i}"]`).getBoundingClientRect(), card = $('.cardk pre').getBoundingClientRect(), to = document.querySelectorAll('.cardk pre')[1].getBoundingClientRect();
    const x0 = card.right - box.left, x1 = to.left - box.left, y0 = a.top + a.height / 2 - box.top, y1 = b.top + b.height / 2 - box.top, m = (x0 + x1) / 2;
    out += `<path d="M${x0} ${y0}C${m} ${y0} ${m} ${y1} ${x1} ${y1}"/><circle cx="${x0}" cy="${y0}" r="7"/><circle cx="${x1}" cy="${y1}" r="7"/>`;
  }
  $('.join svg').innerHTML = out;
}
await document.fonts.ready; join(); addEventListener('resize', join);
for (const stop of document.querySelectorAll('.stops button')) stop.onclick = () => {
  for (const other of stop.parentElement.children) other.ariaPressed = other === stop;
  for (const view of document.querySelectorAll('.views > div')) view.hidden = view.dataset.shot !== stop.dataset.shot;
};
