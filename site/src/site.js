const $ = q => document.querySelector(q), $$ = q => [...document.querySelectorAll(q)];
const html = document.documentElement, root = html.dataset.root;

$('.theme').onclick = () => {
  html.dataset.theme = html.dataset.theme === 'dark' ? 'light' : 'dark';
  try { localStorage.theme = html.dataset.theme; } catch {}
  dispatchEvent(new Event('themechange'));
};

for (const figure of $$('.code')) {
  const button = Object.assign(document.createElement('button'), { className: 'copy', textContent: 'Copy' });
  button.onclick = async () => {
    const text = [...figure.querySelectorAll('.cl')].map(line => ' '.repeat(line.style.getPropertyValue('--i')) + line.textContent).join('\n');
    await navigator.clipboard.writeText(figure.querySelector('pre').classList.contains('sh') ? text.replace(/^\$ /gm, '') : text);
    button.textContent = 'Copied'; setTimeout(() => { button.textContent = 'Copy'; }, 1600);
  };
  figure.append(button);
}

for (const button of $$('.ways button')) button.onclick = () => {
  for (const other of button.parentElement.children) other.ariaPressed = other === button;
  for (const part of button.parentElement.parentElement.querySelectorAll(':scope > [data-way]')) part.hidden = !part.dataset.way.split(' ').includes(button.dataset.way);
};

const side = $('.side details');
if (side) {
  const narrow = matchMedia('(max-width: 860px)'), fit = () => { side.open = !narrow.matches; };
  fit(); narrow.addEventListener('change', fit);
}
const parts = $$('.toc a').map(link => [link, document.getElementById(decodeURIComponent(link.hash.slice(1)))]);
if (parts.length) {
  const mark = () => {
    const end = innerHeight + scrollY >= document.body.scrollHeight - 4;
    const now = end ? parts.at(-1) : parts.findLast(([, part]) => part.getBoundingClientRect().top < 140) ?? parts[0];
    for (const [link] of parts) link.toggleAttribute('aria-current', link === now[0]);
  };
  addEventListener('scroll', mark, { passive: true }); mark();
}

const box = $('.search'), input = box.querySelector('input'), list = box.querySelector('ul');
let index;
async function open() { box.showModal(); input.select(); index ??= await (await fetch(`${root}search.json`)).json(); show(); }
function show() {
  const words = input.value.toLowerCase().split(/\s+/).filter(Boolean);
  const found = index.map(entry => {
    const title = entry.title.toLowerCase(), text = entry.text.toLowerCase();
    if (!words.every(word => title.includes(word) || text.includes(word))) return;
    return { entry, score: words.reduce((sum, word) => sum + (title.includes(word) ? 10 : 0) + Math.min(text.split(word).length - 1, 9), 0) };
  }).filter(Boolean).filter(({ entry }) => words.length || entry.text).sort((a, b) => b.score - a.score).slice(0, 8);
  list.replaceChildren(...found.map(({ entry }) => {
    const item = document.createElement('li'), link = Object.assign(document.createElement('a'), { href: root + entry.url }), where = document.createElement('span');
    where.textContent = entry.where; link.append(entry.title, where); link.onclick = () => box.close(); item.append(link); return item;
  }));
  if (!found.length) { const none = document.createElement('li'); none.textContent = `Nothing found for “${input.value}”.`; list.append(none); }
}
$('.find').onclick = open;
input.oninput = () => index && show();
box.onclick = event => { if (event.target === box) box.close(); };
box.onkeydown = event => {
  const links = [...list.querySelectorAll('a')], at = links.indexOf(document.activeElement);
  if (event.key === 'ArrowDown') { links[Math.min(at + 1, links.length - 1)]?.focus(); event.preventDefault(); }
  if (event.key === 'ArrowUp') { (at > 0 ? links[at - 1] : input).focus(); event.preventDefault(); }
  if (event.key === 'Enter' && document.activeElement === input) { event.preventDefault(); links[0]?.click(); }
};
addEventListener('keydown', event => {
  if ((event.metaKey || event.ctrlKey) && event.key === 'k' || event.key === '/' && !box.open && !/INPUT|TEXTAREA/.test(document.activeElement.tagName)) { event.preventDefault(); if (!box.open) open(); }
});
