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
  for (const part of button.parentElement.parentElement.querySelectorAll(':scope > [data-way]')) part.hidden = part.dataset.way !== button.dataset.way;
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

