const input = document.querySelector('#find'), none = document.querySelector('.none'), all = [...document.querySelectorAll('[data-find]')];
function show() {
  const words = input.value.toLowerCase().split(/\s+/).filter(Boolean);
  for (const item of all) item.hidden = !words.every(word => item.dataset.find.includes(word));
  for (const part of document.querySelectorAll('.part')) part.hidden = [...part.querySelectorAll('[data-find]')].every(item => item.hidden);
  none.hidden = all.some(item => !item.hidden);
  none.querySelector('b').textContent = input.value;
}
input.oninput = show;
input.value = new URLSearchParams(location.search).get('q') ?? '';
show();
