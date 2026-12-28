const $ = (query, from = document) => from.querySelector(query), $$ = (query, from = document) => [...from.querySelectorAll(query)];
const still = matchMedia('(prefers-reduced-motion: reduce)'), headline = $('#headline'), button = $('#play'), pill = $('.still');
let lanes, sides, from, running = false, seen = true, ended = false;

const text = value => `${value.toFixed(+lanes.dataset.digits)} s`;
const say = words => { if (headline.textContent !== words) headline.textContent = words; };
function draw(seconds) {
  const app = +lanes.dataset.app, [first, last] = sides, now = Math.min(seconds, last.total);
  say('settled' in lanes.dataset && seconds >= first.total && seconds < last.total ? `${first.name} is done. ${last.name} is still running.` : lanes.dataset.end);
  for (const { lane, total } of sides) {
    const time = Math.min(seconds, total);
    let start = 0;
    for (const block of $$('.track i', lane)) {
      const size = +block.style.getPropertyValue('--s');
      block.style.setProperty('--p', Math.max(0, Math.min(1, (time - start) / size))); start += size;
    }
    $('.clock', lane).textContent = text(Math.max(0, time - app));
    if (app) $('.of', lane).textContent = `of ${text(time)} in total`;
    lane.classList.toggle('over', seconds >= total);
  }
  $('.clock', pill).textContent = text(now);
  pill.style.setProperty('--p', now / last.total);
  pill.hidden = seen || !(running || ended);
}
function stop(done = false) {
  running = false; ended = done;
  lanes.classList.remove('running');
  button.textContent = 'Run it again';
  draw(Infinity);
}
function tick() {
  if (!running) return;
  const seconds = (performance.now() - from) / 1000, [, last] = sides;
  if (seconds < last.total) { draw(seconds); requestAnimationFrame(tick); return; }
  $('span', pill).textContent = 'settled' in lanes.dataset ? 'is done too' : 'is done'; $('button', pill).textContent = 'Close';
  stop(true);
}
function play() {
  running = true; ended = false; from = performance.now();
  lanes.classList.add('running');
  button.textContent = 'Stop';
  $('b', pill).textContent = 'settled' in lanes.dataset ? sides[1].name : 'The race'; $('span', pill).textContent = 'is still running'; $('button', pill).textContent = 'Stop';
  tick();
}
function choose(id) {
  if (lanes) stop();
  for (const panel of $$('.lanes')) panel.hidden = panel.dataset.race !== id;
  lanes = $('.lanes:not([hidden])');
  sides = $$('.lane', lanes).map(lane => ({ lane, name: $('.who b', lane).textContent, total: +lane.dataset.total })).sort((a, b) => a.total - b.total);
  if (still.matches) stop(); else play();
}

new IntersectionObserver(([entry]) => { seen = entry.isIntersecting; pill.hidden = seen || !(running || ended); }).observe($('.race'));
for (const pick of $$('[data-pick]')) pick.addEventListener('click', () => choose(pick.dataset.pick));
button.onclick = () => running ? stop() : play();
$('button', pill).onclick = () => stop();
const calm = () => { button.hidden = still.matches; if (still.matches) stop(); };
choose($('[data-pick]').dataset.pick);
calm(); still.addEventListener('change', calm);
